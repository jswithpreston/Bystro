// Bystro segment worker.
//
// One worker downloads one byte range (or, for servers without range support, the whole
// body as a single stream) into its slice of the shared `.part` file. The entire
// request + body is wrapped in the retry loop, so a mid-stream failure resumes at the last
// byte that was written instead of aborting the segment.

use crate::rate_limit::RateLimiter;
use crate::sqlite_db::Database;
use anyhow::{anyhow, Context};
use futures_util::StreamExt;
use reqwest::header::{HeaderValue, CONTENT_RANGE, IF_RANGE, RANGE, RETRY_AFTER};
use reqwest::StatusCode;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

pub(crate) const MAX_RETRIES: u32 = 5;
const FLUSH_BYTES: u64 = 512 * 1024;
const FLUSH_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq, Eq)]
pub enum WorkerEnd {
    Done,
    Cancelled,
}

/// The server's copy no longer matches the one we started with (a ranged request was answered
/// with 200, or an `If-Range` / precondition failed). The engine matches on this type to
/// discard the partial file and restart cleanly.
#[derive(Debug)]
pub struct FileChanged(pub String);

impl std::fmt::Display for FileChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the file on the server changed ({})", self.0)
    }
}

impl std::error::Error for FileChanged {}

/// True when `e` (or anything it wraps) is a [`FileChanged`].
pub fn is_file_changed(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.downcast_ref::<FileChanged>().is_some())
}

enum AttemptError {
    Retry(anyhow::Error, Option<Duration>),
    Fatal(anyhow::Error),
}

pub struct TcpWorker {
    pub download_id: String,
    pub segment_id: usize,
    pub url: String,
    pub start_byte: u64,
    pub end_byte: u64,
    /// `false` = single-stream download (no Range header, cannot resume mid-body).
    pub ranged: bool,
    /// Bytes this segment must receive, when known.
    pub expected_len: Option<u64>,
    /// Bytes of this segment already on disk (from a previous run).
    pub initial: u64,
    pub client: Arc<reqwest::Client>,
    pub output_path: PathBuf,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Shared global bandwidth limiter (a limit of 0 means unlimited).
    pub limiter: RateLimiter,
}

/// Parse `bytes <start>-<end>/<total|*>` into `(start, end)`.
pub fn parse_content_range(v: &str) -> Option<(u64, u64)> {
    let rest = v.trim().strip_prefix("bytes")?.trim_start();
    let (range, _total) = rest.split_once('/')?;
    let (a, b) = range.split_once('-')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

pub(crate) fn backoff(failures: u32) -> Duration {
    let base = 500u64
        .saturating_mul(1 << failures.saturating_sub(1).min(6))
        .min(30_000);
    let jitter = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::from(d.subsec_nanos()) % 250)
        .unwrap_or(0);
    Duration::from_millis(base + jitter)
}

impl TcpWorker {
    pub async fn run(
        &self,
        db: &Database,
        cancel: &CancellationToken,
    ) -> anyhow::Result<WorkerEnd> {
        let mut written = self.initial;
        let mut failures = 0u32;
        loop {
            if cancel.is_cancelled() {
                return Ok(WorkerEnd::Cancelled);
            }
            let before = written;
            match self.attempt(&mut written, db, cancel).await {
                Ok(end) => return Ok(end),
                Err(AttemptError::Fatal(e)) => return Err(e),
                Err(AttemptError::Retry(e, hint)) => {
                    if written > before {
                        failures = 0; // made progress, so this is a fresh failure streak
                    }
                    failures += 1;
                    if failures > MAX_RETRIES {
                        return Err(e.context(format!(
                            "segment {} failed after {} retries",
                            self.segment_id, MAX_RETRIES
                        )));
                    }
                    let delay = hint.unwrap_or_else(|| backoff(failures));
                    tracing::warn!(
                        "Worker [{}-{}] {} - retry {} in {:?}",
                        self.download_id,
                        self.segment_id,
                        e,
                        failures,
                        delay
                    );
                    tokio::select! {
                        _ = cancel.cancelled() => return Ok(WorkerEnd::Cancelled),
                        _ = tokio::time::sleep(delay) => {}
                    }
                }
            }
        }
    }

    /// Persist progress off the async threads: SQLite calls block on the connection lock and
    /// on disk, which would otherwise stall every other worker sharing the runtime thread.
    async fn persist(&self, db: &Database, written: u64, status: &'static str) {
        let (db, id, seg) = (db.clone(), self.download_id.clone(), self.segment_id);
        let res = tokio::task::spawn_blocking(move || {
            db.update_segment_progress(&id, seg, written, status)
        })
        .await;
        let res = match res {
            Ok(r) => r.map_err(|e| e.to_string()),
            Err(e) => Err(e.to_string()),
        };
        if let Err(e) = res {
            tracing::warn!(
                "Failed to persist progress for [{}-{}]: {}",
                self.download_id,
                self.segment_id,
                e
            );
        }
    }

    /// Only strong ETags (or HTTP dates) are valid in `If-Range` (RFC 9110 section 13.1.5).
    fn if_range_value(&self) -> Option<HeaderValue> {
        let strong_etag = self
            .etag
            .as_deref()
            .filter(|e| !e.starts_with("W/"))
            .and_then(|e| HeaderValue::from_str(e).ok());
        // A weak or unusable ETag (odd bytes) falls back to Last-Modified when there is one.
        strong_etag.or_else(|| {
            self.last_modified
                .as_deref()
                .and_then(|lm| HeaderValue::from_str(lm).ok())
        })
    }

    async fn attempt(
        &self,
        written: &mut u64,
        db: &Database,
        cancel: &CancellationToken,
    ) -> Result<WorkerEnd, AttemptError> {
        use AttemptError::{Fatal, Retry};

        if !self.ranged {
            *written = 0; // a plain stream cannot be resumed
        }
        if let Some(len) = self.expected_len {
            if *written >= len {
                self.persist(db, *written, "completed").await;
                return Ok(WorkerEnd::Done);
            }
        }
        let from = self.start_byte + *written;

        let mut req = self.client.get(&self.url);
        if self.ranged {
            req = req.header(RANGE, format!("bytes={}-{}", from, self.end_byte));
            if let Some(v) = self.if_range_value() {
                req = req.header(IF_RANGE, v);
            }
        }
        let res = req
            .send()
            .await
            .map_err(|e| Retry(anyhow!("network error: {e}"), None))?;

        let status = res.status();
        if status == StatusCode::PARTIAL_CONTENT && self.ranged {
            let cr = res
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_content_range);
            match cr {
                Some((a, b)) if a == from && b <= self.end_byte => {}
                other => {
                    return Err(Fatal(anyhow!(
                        "server returned unexpected Content-Range {:?} for requested bytes={}-{}",
                        other,
                        from,
                        self.end_byte
                    )))
                }
            }
        } else if status == StatusCode::OK && !self.ranged {
            // full body, as expected
        } else if status == StatusCode::OK || status == StatusCode::PARTIAL_CONTENT {
            return Err(Fatal(anyhow::Error::new(FileChanged(format!(
                "server answered HTTP {status} and ignored the range request"
            )))));
        } else if status == StatusCode::RANGE_NOT_SATISFIABLE {
            return Err(Fatal(anyhow!(
                "range not satisfiable (416) for bytes={}-{}",
                from,
                self.end_byte
            )));
        } else if status == StatusCode::PRECONDITION_FAILED {
            return Err(Fatal(anyhow::Error::new(FileChanged(
                "HTTP 412 precondition failed".to_string(),
            ))));
        } else if status == StatusCode::TOO_MANY_REQUESTS
            || status == StatusCode::SERVICE_UNAVAILABLE
        {
            let hint = res
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .map(|s| Duration::from_secs(s.min(120)));
            return Err(Retry(anyhow!("server busy: {status}"), hint));
        } else if status.is_server_error() {
            return Err(Retry(anyhow!("server error: {status}"), None));
        } else {
            return Err(Fatal(anyhow!("unexpected HTTP status: {status}")));
        }

        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&self.output_path)
            .await
            .with_context(|| format!("failed to open {}", self.output_path.display()))
            .map_err(Fatal)?;
        file.seek(std::io::SeekFrom::Start(from))
            .await
            .context("failed to seek in output file")
            .map_err(Fatal)?;

        let mut stream = res.bytes_stream();
        let mut unflushed = 0u64;
        let mut last_flush = Instant::now();

        loop {
            let item = tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = file.flush().await;
                    self.persist(db, *written, "idle").await;
                    return Ok(WorkerEnd::Cancelled);
                }
                item = stream.next() => item,
            };
            let chunk = match item {
                None => break,
                Some(Err(e)) => {
                    let _ = file.flush().await;
                    self.persist(db, *written, "active").await;
                    return Err(Retry(anyhow!("stream error: {e}"), None));
                }
                Some(Ok(c)) => c,
            };

            // Global speed limit: wait for allowance before writing this chunk.
            tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = file.flush().await;
                    self.persist(db, *written, "idle").await;
                    return Ok(WorkerEnd::Cancelled);
                }
                _ = self.limiter.acquire(chunk.len()) => {}
            }

            let remaining = self.expected_len.map(|l| l.saturating_sub(*written));
            let slice = match remaining {
                Some(r) if (chunk.len() as u64) > r => &chunk[..r as usize],
                _ => &chunk[..],
            };
            file.write_all(slice)
                .await
                .context("failed to write to disk")
                .map_err(Fatal)?;
            *written += slice.len() as u64;
            unflushed += slice.len() as u64;

            if self.expected_len.is_some_and(|l| *written >= l) {
                break;
            }
            if unflushed >= FLUSH_BYTES || last_flush.elapsed() >= FLUSH_INTERVAL {
                self.persist(db, *written, "active").await;
                unflushed = 0;
                last_flush = Instant::now();
            }
        }

        file.flush()
            .await
            .context("failed to flush file")
            .map_err(Fatal)?;

        if let Some(len) = self.expected_len {
            if *written < len {
                self.persist(db, *written, "active").await;
                return Err(Retry(
                    anyhow!("short body: received {} of {} bytes", *written, len),
                    None,
                ));
            }
        }
        self.persist(db, *written, "completed").await;
        tracing::debug!(
            "Worker [{}-{}] completed: {} bytes",
            self.download_id,
            self.segment_id,
            *written
        );
        Ok(WorkerEnd::Done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_parsing() {
        assert_eq!(parse_content_range("bytes 0-99/1000"), Some((0, 99)));
        assert_eq!(parse_content_range("bytes 500-999/*"), Some((500, 999)));
        assert_eq!(parse_content_range("bytes */1000"), None);
        assert_eq!(parse_content_range("items 0-1/2"), None);
        assert_eq!(parse_content_range(""), None);
        assert_eq!(parse_content_range("bytes a-b/c"), None);
    }

    fn worker(etag: Option<&str>, lm: Option<&str>) -> TcpWorker {
        TcpWorker {
            download_id: "d".into(),
            segment_id: 0,
            url: "http://x/".into(),
            start_byte: 0,
            end_byte: 9,
            ranged: true,
            expected_len: Some(10),
            initial: 0,
            client: Arc::new(reqwest::Client::new()),
            output_path: PathBuf::new(),
            etag: etag.map(str::to_string),
            last_modified: lm.map(str::to_string),
            limiter: crate::rate_limit::RateLimiter::unlimited(),
        }
    }

    #[test]
    fn if_range_uses_strong_etag_only() {
        let lm = "Wed, 21 Oct 2015 07:28:00 GMT";
        assert_eq!(
            worker(Some("\"v1\""), Some(lm)).if_range_value().unwrap(),
            "\"v1\""
        );
        // weak ETag must not be sent; Last-Modified is the fallback, else nothing
        assert_eq!(
            worker(Some("W/\"v1\""), Some(lm)).if_range_value().unwrap(),
            lm
        );
        assert!(worker(Some("W/\"v1\""), None).if_range_value().is_none());
        assert!(worker(None, None).if_range_value().is_none());
    }

    #[test]
    fn odd_etag_bytes_do_not_break_if_range() {
        let lm = "Wed, 21 Oct 2015 07:28:00 GMT";
        for bad in ["\"a\nb\"", "\"a\u{7f}\"", "\"\u{0}\""] {
            assert_eq!(worker(Some(bad), Some(lm)).if_range_value().unwrap(), lm);
            assert!(worker(Some(bad), None).if_range_value().is_none());
        }
    }

    #[test]
    fn file_changed_is_detectable_through_context() {
        let e = anyhow::Error::new(FileChanged("x".into())).context("outer");
        assert!(is_file_changed(&e));
        assert!(!is_file_changed(&anyhow!("other")));
        assert!(e.to_string().contains("outer"));
    }

    #[test]
    fn backoff_grows_and_is_capped() {
        assert!(backoff(1) >= Duration::from_millis(500));
        assert!(backoff(2) >= Duration::from_millis(1000));
        assert!(backoff(50) <= Duration::from_millis(30_250));
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Hostile Content-Range values never panic, and valid ones round-trip.
        #[test]
        fn content_range_parser_never_panics(v in "\\PC{0,80}") {
            let _ = parse_content_range(&v);
        }

        #[test]
        fn content_range_round_trips(a in 0u64..u64::MAX / 2, len in 0u64..1_000_000, total in 0u64..u64::MAX / 2) {
            let b = a + len;
            let parsed = parse_content_range(&format!("bytes {a}-{b}/{total}"));
            prop_assert_eq!(parsed, Some((a, b)));
        }
    }
}
