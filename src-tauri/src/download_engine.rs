// Bystro download task: probe the server, plan segments (or fall back to a single stream),
// run workers, then verify, hash and move the finished file into place.

use self::probe as probe_fn;
use crate::rate_limit::RateLimiter;
use crate::resolver;
use crate::security::{sanitize_filename, unique_path};
use crate::segment_allocator::{SegmentAllocator, SegmentRange};
use crate::sqlite_db::{Database, DbDownloadItem};
use crate::tcp_worker::{is_file_changed, parse_content_range, TcpWorker, WorkerEnd};
use anyhow::{anyhow, Context, Result};
use base64::Engine as _;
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

    /// Overlay values from `other` (the resolver's headers win).
    pub fn merge(&mut self, other: &RequestContext) {
        if other.cookie.is_some() {
            self.cookie = other.cookie.clone();
        }
        if other.referer.is_some() {
            self.referer = other.referer.clone();
        }
        if other.user_agent.is_some() {
            self.user_agent = other.user_agent.clone();
        }
    }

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
    /// Integrity value the server advertised (`Digest: sha-256=...` or `Content-MD5`).
    pub server_hash: Option<ExpectedHash>,
}

/// A hash the finished file must match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpectedHash {
    Sha256(String),
    Md5(String),
}

impl ExpectedHash {
    fn label(&self) -> &'static str {
        match self {
            ExpectedHash::Sha256(_) => "SHA-256",
            ExpectedHash::Md5(_) => "MD5",
        }
    }
    fn value(&self) -> &str {
        match self {
            ExpectedHash::Sha256(v) | ExpectedHash::Md5(v) => v,
        }
    }
}

/// Validate a user-supplied SHA-256: 64 hex digits, any case. Returns lowercase.
pub fn normalize_sha256(raw: &str) -> Option<String> {
    let t = raw.trim();
    (t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit())).then(|| t.to_ascii_lowercase())
}

fn b64_to_hex(v: &str, expected_len: usize) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(v.trim().trim_matches(':'))
        .ok()?;
    (bytes.len() == expected_len).then(|| hex::encode(bytes))
}

/// Pull an integrity value out of `Digest` (RFC 3230 `sha-256=<base64>`, possibly one of
/// several comma separated algorithms) or `Content-MD5` (base64). SHA-256 wins over MD5.
pub fn parse_server_hash(digest: Option<&str>, content_md5: Option<&str>) -> Option<ExpectedHash> {
    if let Some(d) = digest {
        for part in d.split(',') {
            if let Some((alg, val)) = part.trim().split_once('=') {
                if alg.trim().eq_ignore_ascii_case("sha-256") {
                    if let Some(h) = b64_to_hex(val, 32) {
                        return Some(ExpectedHash::Sha256(h));
                    }
                }
            }
        }
    }
    content_md5
        .and_then(|v| b64_to_hex(v, 16))
        .map(ExpectedHash::Md5)
}

fn header_string(res: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    res.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

/// Determine size and range support from the server: HEAD first, then `Range: bytes=0-0`.
/// When the server refuses our direct check with an HTTP error (TikTok answers 403 to anything
/// that is not a browser), return a stand-in "web page" probe so the link goes to the yt-dlp
/// resolver instead of failing outright. `None` for other errors (network down, timeout...).
/// Append a plain-language hint when an error means "no route to the server" (ENETUNREACH),
/// typically DNS returning only IPv6 addresses on a machine without IPv6. Other errors are
/// returned untouched.
pub fn with_network_hint(msg: &str) -> String {
    let unreachable = msg.contains("Network is unreachable") || msg.contains("os error 101");
    if unreachable && !msg.contains("Hint: this computer could not reach") {
        format!("{msg} Hint: this computer could not reach the server. Your DNS may be returning only IPv6 addresses for this site while you have no IPv6 connection. Try setting your DNS to 1.1.1.1 or 8.8.8.8, or check your connection.")
    } else {
        msg.to_string()
    }
}

pub fn refusal_as_page(err: &anyhow::Error, url: &str) -> Option<Probe> {
    let text = format!("{err:#}");
    text.contains("server returned HTTP ").then(|| Probe {
        final_url: url.to_string(),
        content_type: Some("text/html".to_string()),
        ..Probe::default()
    })
}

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
            p.server_hash = parse_server_hash(
                header_string(&res, "digest".parse().unwrap()).as_deref(),
                header_string(&res, "content-md5".parse().unwrap()).as_deref(),
            );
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
        // A full 200 describes the whole representation, so its integrity headers apply.
        if p.server_hash.is_none() {
            p.server_hash = parse_server_hash(
                header_string(&res, "digest".parse().unwrap()).as_deref(),
                header_string(&res, "content-md5".parse().unwrap()).as_deref(),
            );
        }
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

/// Hash the file once: SHA-256 always, MD5 only when the server advertised one.
pub(crate) async fn hash_file(path: &Path, want_md5: bool) -> Result<(String, Option<String>)> {
    let mut file = tokio::fs::File::open(path)
        .await
        .context("open for checksum")?;
    let mut sha = Sha256::new();
    let mut md5_ctx = want_md5.then(md5::Context::new);
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf).await.context("read for checksum")?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
        if let Some(m) = md5_ctx.as_mut() {
            m.consume(&buf[..n]);
        }
    }
    Ok((
        hex::encode(sha.finalize()),
        md5_ctx.map(|m| format!("{:x}", m.compute())),
    ))
}

/// Compare computed hashes with the expected one. `Err` carries the user-facing message.
fn check_hash(
    expected: &ExpectedHash,
    sha256: &str,
    md5: &Option<String>,
) -> std::result::Result<(), String> {
    let got = match expected {
        ExpectedHash::Sha256(_) => Some(sha256),
        ExpectedHash::Md5(_) => md5.as_deref(),
    };
    if got == Some(expected.value()) {
        Ok(())
    } else {
        Err(format!(
            "checksum mismatch: expected {} {}, got {}",
            expected.label(),
            expected.value(),
            got.unwrap_or("nothing")
        ))
    }
}

pub(crate) fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

/// Free bytes for unprivileged use on the filesystem holding `path`, if it can be determined.
#[cfg(unix)]
pub fn available_space(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut st = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY: `c` is a valid NUL-terminated path and `st` is a writable statvfs buffer.
    let rc = unsafe { libc::statvfs(c.as_ptr(), st.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    // SAFETY: statvfs returned success, so the struct is initialised.
    let st = unsafe { st.assume_init() };
    #[allow(clippy::unnecessary_cast)] // field widths differ between targets
    Some((st.f_bavail as u64).saturating_mul(st.f_frsize as u64))
}

#[cfg(not(unix))]
pub fn available_space(_path: &Path) -> Option<u64> {
    None
}

/// Fail with a clear message when `need` bytes will not fit. `available` is injected so the
/// decision can be tested without a full disk; `None` (unknown) never blocks a download.
pub fn ensure_free_space(need: u64, available: Option<u64>) -> Result<()> {
    match available {
        Some(have) if have < need => Err(anyhow!(
            "not enough free space: need {}, have {}",
            human_bytes(need),
            human_bytes(have)
        )),
        _ => Ok(()),
    }
}

fn is_cross_device(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::CrossesDevices || e.raw_os_error() == Some(18)
}

/// Copy `reader` into a brand new file at `to` (`create_new`, so an existing file is never
/// overwritten). A partial destination is removed if the copy fails.
async fn copy_into_new<R: tokio::io::AsyncRead + Unpin>(mut reader: R, to: &Path) -> Result<()> {
    let mut dest = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .await
        .with_context(|| format!("failed to create {}", to.display()))?;
    let copied = async {
        tokio::io::copy(&mut reader, &mut dest).await?;
        tokio::io::AsyncWriteExt::flush(&mut dest).await?;
        dest.sync_all().await
    }
    .await;
    if let Err(e) = copied {
        drop(dest);
        tokio::fs::remove_file(to).await.ok();
        return Err(anyhow::Error::new(e).context(format!("failed to copy to {}", to.display())));
    }
    Ok(())
}

/// Move `from` to `to`. Only a cross-device rename (EXDEV) falls back to copy + delete;
/// any other rename failure (permissions, missing directory...) is reported as it is.
pub async fn move_file(from: &Path, to: &Path) -> Result<()> {
    match tokio::fs::rename(from, to).await {
        Ok(()) => Ok(()),
        Err(e) if is_cross_device(&e) => {
            let src = tokio::fs::File::open(from)
                .await
                .with_context(|| format!("failed to open {}", from.display()))?;
            copy_into_new(src, to).await?;
            tokio::fs::remove_file(from).await.ok();
            Ok(())
        }
        Err(e) => Err(anyhow::Error::new(e).context(format!(
            "failed to move {} to {}",
            from.display(),
            to.display()
        ))),
    }
}

impl DownloadTask {
    fn looks_like_page(&self, probe: &Probe, requested_url: &str) -> bool {
        let name = match reqwest::Url::parse(&probe.final_url) {
            Ok(_) => name_from_probe(probe),
            Err(_) => name_from_probe(&Probe {
                final_url: requested_url.to_string(),
                ..Probe::default()
            }),
        };
        resolver::is_web_page(
            probe.content_type.as_deref(),
            probe.content_disposition.as_deref(),
            &name,
        )
    }

    /// Switch this download to the external backend (yt-dlp does the transfer) and run it.
    async fn hand_to_ytdlp(
        &self,
        row: &DbDownloadItem,
        db: &Database,
        cancel: CancellationToken,
    ) -> Result<Outcome> {
        db.set_kind(&self.id, crate::kind::Kind::External)?;
        db.log(&format!(
            "Download [{}] is a streaming video; yt-dlp will download it",
            self.id
        ))
        .ok();
        crate::delegated::run(self, row, db, cancel).await
    }

    pub fn part_path(&self) -> PathBuf {
        self.temp_dir.join(format!("{}.part", self.id))
    }

    pub async fn execute(&self, db: &Database, cancel: CancellationToken) -> Result<Outcome> {
        let mut row = db
            .get_download(&self.id)?
            .ok_or_else(|| anyhow!("download {} not found", self.id))?;
        tokio::fs::create_dir_all(&self.temp_dir).await?;
        let part = self.part_path();

        let mut client = Arc::new(build_client_with(self.request_context.headers())?);

        // File-sharing links (Drive, Dropbox, OneDrive, MediaFire) are turned into the direct
        // file URL first. The stored URL stays the share link; it is resolved again on resume.
        let shared = tokio::select! {
            _ = cancel.cancelled() => return Ok(Outcome::Paused),
            r = crate::sites::resolve(&row.url, &self.request_context) => r,
        };
        match shared {
            Ok(Some(s)) => {
                let mut ctx = self.request_context.clone();
                ctx.merge(&s.headers);
                client = Arc::new(build_client_with(ctx.headers())?);
                if row.name.trim().is_empty() {
                    if let Some(n) = s.name.as_deref().map(sanitize_filename) {
                        row.name = n;
                        db.set_name(&self.id, &row.name)?;
                    }
                }
                row.url = s.url;
            }
            Ok(None) => {}
            Err(msg) => {
                db.set_failed(&self.id, &msg)?;
                db.log(&format!("Download [{}] failed: {msg}", self.id))
                    .ok();
                return Err(anyhow!(msg));
            }
        }

        // If the server refuses the direct check (HTTP 403 etc.), the link may still be a video
        // page that yt-dlp can open: remember the refusal and let the page flow below try.
        let mut refusal: Option<String> = None;
        let mut probe = tokio::select! {
            _ = cancel.cancelled() => return Ok(Outcome::Paused),
            p = probe_fn(&client, &row.url) => match p {
                Ok(p) => p,
                Err(e) => match refusal_as_page(&e, &row.url) {
                    Some(page) => {
                        refusal = Some(format!("{e:#}"));
                        page
                    }
                    None => return Err(e),
                },
            },
        };

        // A streaming manifest (HLS/DASH) is not a file either: yt-dlp downloads and joins it.
        if resolver::is_stream_manifest(probe.content_type.as_deref(), &probe.final_url) {
            if row.name.trim().is_empty() {
                let leaf = crate::security::name_from_url(
                    &reqwest::Url::parse(&probe.final_url).unwrap_or_else(|_| {
                        reqwest::Url::parse("http://invalid.invalid/video").expect("static url")
                    }),
                );
                let stem = leaf.rsplit_once('.').map(|(s, _)| s).unwrap_or(&leaf);
                row.name = sanitize_filename(&format!("{stem}.mp4"));
                db.set_name(&self.id, &row.name)?;
            }
            return self.hand_to_ytdlp(&row, db, cancel).await;
        }

        // A web page is not a file. Try to find the real media behind it, or fail clearly.
        if self.looks_like_page(&probe, &row.url) {
            let resolved = tokio::select! {
                _ = cancel.cancelled() => return Ok(Outcome::Paused),
                r = resolver::resolve_media(&row.url) => r,
            };
            let msg = match resolved {
                Ok(resolver::Media::Streaming { title }) => {
                    // The page only offers HLS/DASH: yt-dlp downloads it itself.
                    row.name = sanitize_filename(&format!("{title}.mp4"));
                    db.set_name(&self.id, &row.name)?;
                    return self.hand_to_ytdlp(&row, db, cancel).await;
                }
                Ok(resolver::Media::Direct(r)) => {
                    let mut ctx = self.request_context.clone();
                    ctx.merge(&r.headers);
                    client = Arc::new(build_client_with(ctx.headers())?);
                    let media_probe = tokio::select! {
                        _ = cancel.cancelled() => return Ok(Outcome::Paused),
                        p = probe_fn(&client, &r.url) => p,
                    };
                    match media_probe {
                        Err(e) => {
                            // Some sites (TikTok) only serve the media link to yt-dlp's own
                            // session. Bystro cannot fetch it, so yt-dlp downloads it instead.
                            db.log(&format!(
                                "Download [{}]: Bystro could not fetch the media link itself ({e:#}); yt-dlp will download it",
                                self.id
                            ))
                            .ok();
                            if row.name.trim().is_empty() {
                                row.name = r.name;
                                db.set_name(&self.id, &row.name)?;
                            }
                            return self.hand_to_ytdlp(&row, db, cancel).await;
                        }
                        Ok(p) => {
                            db.set_resolved(&self.id, &r.url, &r.name)?;
                            db.log(&format!(
                                "Download [{}] resolved to a media file: {}",
                                self.id, r.name
                            ))
                            .ok();
                            row.url = r.url;
                            row.name = r.name;
                            probe = p;
                        }
                    }
                    self.looks_like_page(&probe, &row.url).then(|| {
                        "yt-dlp returned another web page instead of a media file".to_string()
                    })
                }
                Err(e) => Some(e.user_message()),
            };
            if let Some(mut msg) = msg {
                if let Some(r) = &refusal {
                    msg = format!("{msg} (the server also refused a direct download: {r})");
                }
                db.set_failed(&self.id, &msg)?;
                db.log(&format!("Download [{}] failed: {msg}", self.id))
                    .ok();
                return Err(anyhow!(msg));
            }
        }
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
            if let Some(size) = probe.size {
                ensure_free_space(size, available_space(&self.temp_dir))?;
            }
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
            if is_file_changed(&e) {
                // The partial data belongs to a different version of the file: throw it away
                // so a retry starts from scratch instead of mixing two versions.
                tokio::fs::remove_file(&part).await.ok();
                db.replace_segments(&self.id, &[])?;
                db.set_failed(&self.id, &format!("{e:#}"))?;
            }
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
        let expected = db
            .get_expected_sha256(&self.id)?
            .as_deref()
            .and_then(normalize_sha256)
            .map(ExpectedHash::Sha256)
            .or_else(|| probe.server_hash.clone());
        let want_md5 = matches!(expected, Some(ExpectedHash::Md5(_)));
        let (checksum, md5) = hash_file(&part, want_md5).await?;
        if let Some(exp) = &expected {
            if let Err(msg) = check_hash(exp, &checksum, &md5) {
                // Corrupt data never reaches the save directory, and a retry starts over.
                tokio::fs::remove_file(&part).await.ok();
                db.replace_segments(&self.id, &[])?;
                db.set_failed(&self.id, &msg)?;
                db.log(&format!("Download [{}] failed: {msg}", self.id))
                    .ok();
                return Err(anyhow!(msg));
            }
        }

        tokio::fs::create_dir_all(&self.save_dir).await?;
        let dest = unique_path(&self.save_dir, &sanitize_filename(&row.name));
        move_file(&part, &dest).await?;

        db.set_completed(&self.id, &dest.to_string_lossy(), &checksum)?;
        db.log(&format!(
            "Download [{}] completed: {} (SHA-256 {}: {})",
            self.id,
            row.name,
            if expected.is_some() {
                "verified"
            } else {
                "computed"
            },
            checksum
        ))
        .ok();
        Ok(Outcome::Completed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_hint_added_only_for_unreachable_errors() {
        let raw = "failed to probe server: error sending request for url (https://x/): client error (Connect): tcp connect error: Network is unreachable (os error 101)";
        let hinted = with_network_hint(raw);
        assert!(hinted.starts_with(raw));
        assert!(hinted.contains("Hint:") && hinted.contains("IPv6"));
        assert_eq!(with_network_hint(&hinted), hinted, "not added twice");
        let ytdlp = "yt-dlp failed: ERROR: [Errno 101] Network is unreachable";
        assert!(with_network_hint(ytdlp).contains("Hint:"));
        for other in [
            "server returned HTTP 404",
            "connection refused (os error 111)",
        ] {
            assert_eq!(with_network_hint(other), other);
        }
    }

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

#[cfg(test)]
mod integrity_and_io_tests {
    use super::*;

    #[test]
    fn free_space_check_reports_need_and_have() {
        assert!(ensure_free_space(100, Some(100)).is_ok());
        assert!(ensure_free_space(100, None).is_ok());
        let e = ensure_free_space(3 * 1024 * 1024, Some(1024)).unwrap_err();
        assert_eq!(
            e.to_string(),
            "not enough free space: need 3.0 MiB, have 1.0 KiB"
        );
    }

    #[cfg(unix)]
    #[test]
    fn available_space_reads_a_real_filesystem() {
        assert!(available_space(&std::env::temp_dir()).is_some());
        assert!(available_space(Path::new("/definitely/not/here")).is_none());
    }

    #[test]
    fn parses_digest_and_content_md5() {
        let sha = base64::engine::general_purpose::STANDARD.encode(Sha256::digest(b"abc"));
        let hex_sha = hex::encode(Sha256::digest(b"abc"));
        assert_eq!(
            parse_server_hash(Some(&format!("md5=zz, SHA-256={sha}")), None),
            Some(ExpectedHash::Sha256(hex_sha.clone()))
        );
        let md5 = base64::engine::general_purpose::STANDARD.encode(md5::compute(b"abc").0);
        assert_eq!(
            parse_server_hash(None, Some(&md5)),
            Some(ExpectedHash::Md5(format!("{:x}", md5::compute(b"abc"))))
        );
        // sha-256 beats md5; garbage and wrong lengths are ignored
        assert_eq!(
            parse_server_hash(Some(&format!("sha-256={sha}")), Some(&md5)),
            Some(ExpectedHash::Sha256(hex_sha))
        );
        assert_eq!(parse_server_hash(Some("sha-256=AAAA"), Some("!!")), None);
    }

    #[test]
    fn normalizes_user_sha256() {
        let h = "AB".repeat(32);
        assert_eq!(normalize_sha256(&format!(" {h} ")), Some(h.to_lowercase()));
        assert_eq!(normalize_sha256("abc"), None);
        assert_eq!(normalize_sha256(&"g".repeat(64)), None);
    }

    #[test]
    fn mismatch_message_is_clear() {
        let exp = ExpectedHash::Sha256("aa".repeat(32));
        let err = check_hash(&exp, &"bb".repeat(32), &None).unwrap_err();
        assert!(err.starts_with("checksum mismatch"), "{err}");
        assert!(check_hash(&exp, &"aa".repeat(32), &None).is_ok());
        let md = ExpectedHash::Md5("cc".repeat(16));
        assert!(check_hash(&md, "x", &Some("cc".repeat(16))).is_ok());
        assert!(check_hash(&md, "x", &None).is_err());
    }

    #[test]
    fn only_exdev_counts_as_cross_device() {
        assert!(is_cross_device(&std::io::Error::from_raw_os_error(18)));
        assert!(is_cross_device(&std::io::ErrorKind::CrossesDevices.into()));
        assert!(!is_cross_device(&std::io::Error::from_raw_os_error(13)));
        assert!(!is_cross_device(&std::io::ErrorKind::NotFound.into()));
    }

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("bystro-mv-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[tokio::test]
    async fn copy_fallback_never_overwrites_an_existing_file() {
        let d = tmp();
        std::fs::write(d.join("dest"), b"keep").unwrap();
        let err = copy_into_new(&b"new"[..], &d.join("dest")).await;
        assert!(err.is_err());
        assert_eq!(std::fs::read(d.join("dest")).unwrap(), b"keep");
        copy_into_new(&b"new"[..], &d.join("fresh")).await.unwrap();
        assert_eq!(std::fs::read(d.join("fresh")).unwrap(), b"new");
        std::fs::remove_dir_all(d).ok();
    }

    struct FailingReader(bool);
    impl tokio::io::AsyncRead for FailingReader {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            if self.0 {
                return std::task::Poll::Ready(Err(std::io::Error::other("disk gone")));
            }
            self.0 = true;
            buf.put_slice(b"partial");
            std::task::Poll::Ready(Ok(()))
        }
    }

    #[tokio::test]
    async fn failed_copy_removes_the_partial_destination() {
        let d = tmp();
        let dest = d.join("out");
        assert!(copy_into_new(FailingReader(false), &dest).await.is_err());
        assert!(!dest.exists());
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn move_file_reports_non_exdev_failures_without_copying() {
        let d = tmp();
        std::fs::write(d.join("src"), b"x").unwrap();
        // destination directory does not exist: ENOENT, not EXDEV, so no fallback
        let err = move_file(&d.join("src"), &d.join("nodir/out")).await;
        assert!(err.is_err());
        assert!(d.join("src").exists());
        move_file(&d.join("src"), &d.join("ok")).await.unwrap();
        assert!(d.join("ok").exists() && !d.join("src").exists());
        std::fs::remove_dir_all(d).ok();
    }
}
