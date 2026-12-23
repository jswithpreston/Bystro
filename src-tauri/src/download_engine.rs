// Bystro download task: probe the server, plan segments (or fall back to a single stream),
// run workers, then verify, hash and move the finished file into place.

use crate::rate_limit::RateLimiter;
use crate::security::{sanitize_filename, unique_path};
use crate::segment_allocator::{SegmentAllocator, SegmentRange};
use crate::sqlite_db::Database;
use crate::tcp_worker::{parse_content_range, TcpWorker, WorkerEnd};
use anyhow::{anyhow, Context, Result};
use reqwest::header::{
    ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG,
    LAST_MODIFIED, RANGE,
};
use reqwest::StatusCode;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Paused,
}

pub struct DownloadTask {
    pub id: String,
    pub connections_count: usize,
    pub temp_dir: PathBuf,
    pub save_dir: PathBuf,
    /// Browser context (cookies, referrer, user agent) for authenticated downloads.
    /// Held in memory only; never written to the database or the logs.
    pub request_context: RequestContext,
    /// Global bandwidth limiter shared with every other download.
    pub limiter: RateLimiter,
}

/// Request context forwarded by the browser extension so signed-URL and logged-in
/// downloads work. Values are untrusted, so `headers()` drops anything that is not a
/// valid header value, and the cookie is marked sensitive so it is never debug-printed.
#[derive(Clone, Default)]
pub struct RequestContext {
    pub cookie: Option<String>,
    pub referer: Option<String>,
    pub user_agent: Option<String>,
}

impl std::fmt::Debug for RequestContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RequestContext")
            .field("cookie", &self.cookie.as_ref().map(|_| "<redacted>"))
            .field("referer", &self.referer)
            .field("user_agent", &self.user_agent)
            .finish()
    }
}

impl RequestContext {
    const MAX_VALUE_BYTES: usize = 8 * 1024;

    pub fn is_empty(&self) -> bool {
        self.cookie.is_none() && self.referer.is_none() && self.user_agent.is_none()
    }

    pub fn headers(&self) -> reqwest::header::HeaderMap {
        use reqwest::header::{HeaderMap, HeaderValue, COOKIE, REFERER, USER_AGENT};
        let mut map = HeaderMap::new();
        let mut put = |name, value: &Option<String>, sensitive: bool| {
            let Some(v) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) else {
                return;
            };
            if v.len() > Self::MAX_VALUE_BYTES {
                return;
            }
            if let Ok(mut hv) = HeaderValue::from_str(v) {
                hv.set_sensitive(sensitive);
                map.insert(name, hv);
            }
        };
        put(COOKIE, &self.cookie, true);
        put(REFERER, &self.referer, false);
        put(USER_AGENT, &self.user_agent, false);
        map
    }
}

/// What the server told us about the resource.
#[derive(Debug, Default)]
pub struct Probe {
    pub size: Option<u64>,
    pub accept_ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub final_url: String,
    pub content_disposition: Option<String>,
    pub content_type: Option<String>,
}

fn header_string(res: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    res.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

/// Determine size and range support from the server: HEAD first, then `Range: bytes=0-0`.
pub async fn probe(client: &reqwest::Client, url: &str) -> Result<Probe> {
    let mut p = Probe {
        final_url: url.to_string(),
        ..Probe::default()
    };

    // Some servers reject HEAD (405) - that is not fatal, we fall through to the ranged GET.
    if let Ok(res) = client.head(url).send().await {
        if res.status().is_success() {
            p.final_url = res.url().to_string();
            p.size = header_string(&res, CONTENT_LENGTH).and_then(|s| s.parse().ok());
            p.accept_ranges = header_string(&res, ACCEPT_RANGES)
                .is_some_and(|v| v.to_ascii_lowercase().contains("bytes"));
            p.etag = header_string(&res, ETAG);
            p.last_modified = header_string(&res, LAST_MODIFIED);
            p.content_disposition = header_string(&res, CONTENT_DISPOSITION);
            p.content_type = header_string(&res, CONTENT_TYPE);
            if p.size.is_some() && p.accept_ranges {
                return Ok(p);
            }
        }
    }

    let res = client
        .get(&p.final_url)
        .header(RANGE, "bytes=0-0")
        .send()
        .await
        .context("failed to probe server")?;
    let status = res.status();
    if status == StatusCode::PARTIAL_CONTENT {
        let cr = header_string(&res, CONTENT_RANGE);
        p.accept_ranges = cr.as_deref().and_then(parse_content_range).is_some();
        // total size is the part after '/'
        p.size = cr
            .as_deref()
            .and_then(|v| v.rsplit('/').next())
            .and_then(|t| t.trim().parse().ok());
    } else if status.is_success() {
        p.accept_ranges = false;
        p.size = p
            .size
            .or_else(|| header_string(&res, CONTENT_LENGTH).and_then(|s| s.parse().ok()));
    } else {
        return Err(anyhow!("server returned HTTP {status}"));
    }
    p.final_url = res.url().to_string();
    p.etag = p.etag.or_else(|| header_string(&res, ETAG));
    p.last_modified = p
        .last_modified
        .or_else(|| header_string(&res, LAST_MODIFIED));
    p.content_disposition = p
        .content_disposition
        .or_else(|| header_string(&res, CONTENT_DISPOSITION));
    p.content_type = p.content_type.or_else(|| header_string(&res, CONTENT_TYPE));
    // dropping `res` closes the connection without reading the body
    Ok(p)
}

/// File name for a download that was queued without one: `Content-Disposition`, then the
/// last segment of the final URL (after redirects). Always passed through the sanitizer.
fn name_from_probe(probe: &Probe) -> String {
    if let Some(name) = probe
        .content_disposition
        .as_deref()
        .and_then(crate::meta::parse_content_disposition)
    {
        let cleaned = sanitize_filename(&name);
        if cleaned != "download.bin" || name.trim() == "download.bin" {
            return cleaned;
        }
    }
    match reqwest::Url::parse(&probe.final_url) {
        Ok(u) => crate::security::name_from_url(&u),
        Err(_) => sanitize_filename(""),
    }
}

pub fn build_client() -> Result<reqwest::Client> {
    build_client_with(reqwest::header::HeaderMap::new())
}

pub fn build_client_with(default_headers: reqwest::header::HeaderMap) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .default_headers(default_headers)
        .tcp_keepalive(Some(Duration::from_secs(60)))
        .connect_timeout(Duration::from_secs(30))
        // Idle timeout per read, NOT a cap on the whole transfer, so long downloads work.
        .read_timeout(Duration::from_secs(60))
        // Byte offsets must refer to the on-the-wire representation.
        .no_gzip()
        .no_brotli()
        .build()?)
}

/// Is the partial data from a previous run still valid for the server's current state?
fn can_resume(
    probe: &Probe,
    stored_total: u64,
    stored_etag: &Option<String>,
    stored_lm: &Option<String>,
    has_segments: bool,
    part_exists: bool,
) -> bool {
    let Some(size) = probe.size else { return false };
    if !(probe.accept_ranges && has_segments && part_exists && stored_total == size) {
        return false;
    }
    match (stored_etag, &probe.etag) {
        (Some(a), Some(b)) => a == b,
        (None, None) => match (stored_lm, &probe.last_modified) {
            (Some(a), Some(b)) => a == b,
            // no validators on either side: same size is the best check available
            (None, None) => true,
            _ => false,
        },
        _ => false,
    }
}

async fn sha256_file(path: &Path) -> Result<String> {
    let mut file = tokio::fs::File::open(path)
        .await
        .context("open for checksum")?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf).await.context("read for checksum")?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Rename, falling back to copy + delete across filesystems.
async fn move_file(from: &Path, to: &Path) -> Result<()> {
    if tokio::fs::rename(from, to).await.is_ok() {
        return Ok(());
    }
    tokio::fs::copy(from, to)
        .await
        .with_context(|| format!("failed to copy to {}", to.display()))?;
    tokio::fs::remove_file(from).await.ok();
    Ok(())
}

impl DownloadTask {
    pub fn part_path(&self) -> PathBuf {
        self.temp_dir.join(format!("{}.part", self.id))
    }

    pub async fn execute(&self, db: &Database, cancel: CancellationToken) -> Result<Outcome> {
        let mut row = db
            .get_download(&self.id)?
            .ok_or_else(|| anyhow!("download {} not found", self.id))?;
        tokio::fs::create_dir_all(&self.temp_dir).await?;
        let part = self.part_path();

        let client = Arc::new(build_client_with(self.request_context.headers())?);
        let probe = tokio::select! {
            _ = cancel.cancelled() => return Ok(Outcome::Paused),
            p = probe(&client, &row.url) => p?,
        };
        tracing::info!(
            "[{}] size={:?} ranges={} etag={:?}",
            self.id,
            probe.size,
            probe.accept_ranges,
            probe.etag
        );

        if row.name.trim().is_empty() {
            // Queued without a name (browser hand-off): take it from the server.
            row.name = name_from_probe(&probe);
            db.set_name(&self.id, &row.name)?;
        }

        let stored = db.get_segments(&self.id)?;
        let resume = can_resume(
            &probe,
            row.total_size,
            &row.etag,
            &row.last_modified,
            !stored.is_empty(),
            part.exists(),
        );

        let ranged = probe.accept_ranges && probe.size.is_some();
        let segments: Vec<SegmentRange> = if resume {
            stored
                .iter()
                .map(|s| SegmentRange {
                    id: s.segment_id,
                    start_byte: s.start_byte,
                    end_byte: s.end_byte,
                })
                .collect()
        } else {
            let segs = match (probe.size, ranged) {
                (Some(0), _) => Vec::new(),
                (Some(size), true) => SegmentAllocator::divide_range(size, self.connections_count),
                (Some(size), false) => vec![SegmentRange {
                    id: 0,
                    start_byte: 0,
                    end_byte: size - 1,
                }],
                (None, _) => vec![SegmentRange {
                    id: 0,
                    start_byte: 0,
                    end_byte: 0,
                }],
            };
            db.replace_segments(&self.id, &segs)?;
            let file = tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&part)
                .await
                .with_context(|| format!("failed to create {}", part.display()))?;
            if let Some(size) = probe.size {
                file.set_len(size)
                    .await
                    .context("failed to allocate disk space (is the disk full?)")?;
            }
            segs
        };

        db.set_remote_info(
            &self.id,
            probe.size.unwrap_or(0),
            probe.etag.as_deref(),
            probe.last_modified.as_deref(),
            probe.accept_ranges,
        )?;
        db.update_status(&self.id, "downloading")?;

        // Workers share a child token so one failure stops its siblings.
        let child = cancel.child_token();
        let mut set = JoinSet::new();
        for seg in &segments {
            let len = seg.end_byte - seg.start_byte + 1;
            let expected_len = match (ranged, probe.size) {
                (true, _) => Some(len),
                (false, Some(size)) => Some(size),
                (false, None) => None,
            };
            let initial = if resume {
                stored
                    .iter()
                    .find(|s| s.segment_id == seg.id)
                    .map(|s| s.downloaded.min(len))
                    .unwrap_or(0)
            } else {
                0
            };
            let worker = TcpWorker {
                download_id: self.id.clone(),
                segment_id: seg.id,
                url: probe.final_url.clone(),
                start_byte: seg.start_byte,
                end_byte: seg.end_byte,
                ranged,
                expected_len,
                initial,
                client: Arc::clone(&client),
                output_path: part.clone(),
                etag: probe.etag.clone(),
                last_modified: probe.last_modified.clone(),
                limiter: self.limiter.clone(),
            };
            let db = db.clone();
            let token = child.clone();
            set.spawn(async move { worker.run(&db, &token).await });
        }

        let mut first_err: Option<anyhow::Error> = None;
        while let Some(joined) = set.join_next().await {
            let result = joined
                .map_err(|e| anyhow!("worker task panicked: {e}"))
                .and_then(|r| r);
            match result {
                Ok(WorkerEnd::Done) | Ok(WorkerEnd::Cancelled) => {}
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                        child.cancel();
                    }
                }
            }
        }
        if let Some(e) = first_err {
            return Err(e);
        }
        if cancel.is_cancelled() {
            return Ok(Outcome::Paused);
        }

        // Finalize
        let total = tokio::fs::metadata(&part).await?.len();
        if let Some(size) = probe.size {
            if total != size {
                return Err(anyhow!(
                    "file size mismatch: expected {size}, found {total}"
                ));
            }
        } else {
            db.set_total_size(&self.id, total)?;
        }
        let checksum = sha256_file(&part).await?;

        tokio::fs::create_dir_all(&self.save_dir).await?;
        let dest = unique_path(&self.save_dir, &sanitize_filename(&row.name));
        move_file(&part, &dest).await?;

        db.set_completed(&self.id, &dest.to_string_lossy(), &checksum)?;
        db.log(&format!(
            "Download [{}] completed: {} (SHA-256 computed: {})",
            self.id, row.name, checksum
        ))
        .ok();
        Ok(Outcome::Completed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(size: Option<u64>, ranges: bool, etag: Option<&str>) -> Probe {
        Probe {
            size,
            accept_ranges: ranges,
            etag: etag.map(str::to_string),
            ..Probe::default()
        }
    }

    #[test]
    fn resume_requires_matching_validators_and_range_support() {
        let e = Some("\"a\"".to_string());
        assert!(can_resume(
            &p(Some(10), true, Some("\"a\"")),
            10,
            &e,
            &None,
            true,
            true
        ));
        assert!(!can_resume(
            &p(Some(10), true, Some("\"b\"")),
            10,
            &e,
            &None,
            true,
            true
        ));
        assert!(!can_resume(
            &p(Some(11), true, Some("\"a\"")),
            10,
            &e,
            &None,
            true,
            true
        ));
        assert!(!can_resume(
            &p(Some(10), false, Some("\"a\"")),
            10,
            &e,
            &None,
            true,
            true
        ));
        assert!(!can_resume(
            &p(Some(10), true, Some("\"a\"")),
            10,
            &e,
            &None,
            true,
            false
        ));
        assert!(!can_resume(
            &p(None, true, None),
            0,
            &None,
            &None,
            true,
            true
        ));
        assert!(can_resume(
            &p(Some(10), true, None),
            10,
            &None,
            &None,
            true,
            true
        ));
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;

    fn probe(cd: Option<&str>, url: &str) -> Probe {
        Probe {
            final_url: url.into(),
            content_disposition: cd.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn prefers_content_disposition_then_url() {
        let p = probe(
            Some("attachment; filename=\"a b.iso\""),
            "https://x.test/get?id=7",
        );
        assert_eq!(name_from_probe(&p), "a b.iso");
        let p = probe(None, "https://x.test/files/data.tar.gz?token=1");
        assert_eq!(name_from_probe(&p), "data.tar.gz");
    }

    #[test]
    fn hostile_disposition_is_sanitized() {
        let p = probe(
            Some("attachment; filename=\"../../etc/passwd\""),
            "https://x.test/f",
        );
        assert_eq!(name_from_probe(&p), "passwd");
    }
}

#[cfg(test)]
mod request_context_tests {
    use super::RequestContext;

    #[test]
    fn builds_headers_and_skips_invalid_or_oversized_values() {
        let ctx = RequestContext {
            cookie: Some("a=b".into()),
            referer: Some("https://x.example/".into()),
            user_agent: Some("bad\r\nInjected: 1".into()),
        };
        let h = ctx.headers();
        assert_eq!(h.get("cookie").unwrap(), "a=b");
        assert!(h.get("cookie").unwrap().is_sensitive());
        assert_eq!(h.get("referer").unwrap(), "https://x.example/");
        assert!(
            h.get("user-agent").is_none(),
            "CRLF injection must be dropped"
        );

        let big = RequestContext {
            cookie: Some("x".repeat(RequestContext::MAX_VALUE_BYTES + 1)),
            ..Default::default()
        };
        assert!(big.headers().is_empty());
        assert!(RequestContext::default().is_empty());
        assert!(
            !format!("{ctx:?}").contains("a=b"),
            "cookie must not appear in Debug"
        );
    }
}
