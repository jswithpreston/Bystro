//! FTP and FTPS downloads (`ftp://` and `ftps://`, explicit TLS via `AUTH TLS`).
//!
//! Contract shared by every backend: `run` returns `Outcome::Completed` when the finished
//! file is in the save directory and the row is marked completed in the database
//! (`Database::set_completed`), `Outcome::Paused` when `cancel` fired, and an error
//! (the manager then marks the row failed with that message) otherwise.
//!
//! Credentials: `ftp://user:pass@host/file` is accepted, but the userinfo is stripped by
//! `split_credentials` before the URL reaches the database, and the credentials live in an
//! in-memory map keyed by download id (`register_credentials`). They are never written to
//! disk or logged, and `Creds` redacts itself in `Debug`. Consequence: a download that is
//! resumed after Bystro restarts has lost its password and fails with a message asking the
//! user to add the link again.
//!
//! Progress is reported through one segment row (like the HTTP engine's segments) so the
//! existing UI events work unchanged. Resume uses `REST` from the `.part` file in the temp
//! directory, guarded by the file size and `MDTM` (stored in the `etag` column).

use crate::download_engine::{
    available_space, ensure_free_space, hash_file, human_bytes, move_file, DownloadTask, Outcome,
};
use crate::rate_limit::RateLimiter;
use crate::security::{sanitize_filename, unique_path};
use crate::segment_allocator::SegmentRange;
use crate::sqlite_db::{Database, DbDownloadItem};
use anyhow::{anyhow, Context, Result};
use percent_encoding::percent_decode_str;
use std::collections::HashMap;
use std::io::SeekFrom;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use suppaftp::tokio::{AsyncRustlsConnector, AsyncRustlsFtpStream};
use suppaftp::types::FileType;
use suppaftp::{FtpError, Mode};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const IO_TIMEOUT: Duration = Duration::from_secs(30);
const FLUSH_BYTES: u64 = 512 * 1024;
const FLUSH_INTERVAL: Duration = Duration::from_secs(1);

/// FTP login. Held in memory only.
#[derive(Clone)]
pub struct Creds {
    user: String,
    pass: String,
}

impl std::fmt::Debug for Creds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Creds")
            .field("user", &self.user)
            .field("pass", &"<redacted>")
            .finish()
    }
}

fn store() -> &'static Mutex<HashMap<String, Creds>> {
    static STORE: OnceLock<Mutex<HashMap<String, Creds>>> = OnceLock::new();
    STORE.get_or_init(Default::default)
}

/// Remember the login for download `id` (memory only).
pub fn register_credentials(id: &str, creds: Creds) {
    store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id.to_string(), creds);
}

pub fn forget_credentials(id: &str) {
    store().lock().unwrap_or_else(|e| e.into_inner()).remove(id);
}

fn credentials_for(id: &str) -> Option<Creds> {
    store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .cloned()
}

fn dec(s: &str) -> String {
    percent_decode_str(s).decode_utf8_lossy().into_owned()
}

/// Split `ftp://user:pass@host/x` into the URL without userinfo (safe to store and log)
/// and the decoded login. Non-FTP and credential-free URLs come back unchanged.
pub fn split_credentials(url: &str) -> (String, Option<Creds>) {
    let Ok(mut u) = reqwest::Url::parse(url) else {
        return (url.to_string(), None);
    };
    if !matches!(u.scheme(), "ftp" | "ftps") || (u.username().is_empty() && u.password().is_none())
    {
        return (url.to_string(), None);
    }
    let creds = Creds {
        user: dec(u.username()),
        pass: dec(u.password().unwrap_or("")),
    };
    u.set_username("").ok();
    u.set_password(None).ok();
    (u.to_string(), Some(creds))
}

/// A parsed, validated FTP link.
#[derive(Debug, PartialEq)]
struct Target {
    host: String,
    port: u16,
    tls: bool,
    /// Absolute remote path, e.g. `/pub/a.iso`. Components are percent-decoded and checked.
    path: String,
    /// Last path component, sanitized for the local file system.
    name: String,
}

/// Parse and validate a link. Rejects directories, `..` components and anything that could
/// inject a second FTP command (CR/LF/NUL in the path).
fn parse_target(url: &str) -> Result<Target> {
    let u = reqwest::Url::parse(url).map_err(|e| anyhow!("Invalid FTP link: {e}"))?;
    let tls = match u.scheme() {
        "ftp" => false,
        "ftps" => true,
        s => return Err(anyhow!("Not an FTP link: {s}")),
    };
    let host = u
        .host_str()
        .ok_or_else(|| anyhow!("FTP link has no host"))?
        .trim_matches(['[', ']'])
        .to_string();
    let raw_path = u.path();
    if raw_path.is_empty() || raw_path.ends_with('/') {
        return Err(anyhow!(
            "This FTP link points to a folder. Bystro downloads single files, so link to a file."
        ));
    }
    let mut parts = Vec::new();
    for seg in raw_path.split('/').skip(1) {
        let seg = dec(seg);
        if seg == ".." || seg == "." || seg.contains(['/', '\0', '\r', '\n']) {
            return Err(anyhow!("FTP link contains an unsafe path"));
        }
        if !seg.is_empty() {
            parts.push(seg);
        }
    }
    let leaf = parts
        .last()
        .ok_or_else(|| anyhow!("FTP link has no file name"))?;
    let name = sanitize_filename(leaf);
    Ok(Target {
        host,
        port: u.port().unwrap_or(21),
        tls,
        path: format!("/{}", parts.join("/")),
        name,
    })
}

/// Errors that a retry cannot fix.
#[derive(Debug)]
struct Fatal(String);
impl std::fmt::Display for Fatal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Fatal {}

fn fatal(msg: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(Fatal(msg.into()))
}

fn is_fatal(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.is::<Fatal>())
}

fn reply_text(r: &suppaftp::types::Response) -> String {
    String::from_utf8_lossy(&r.body).trim().to_string()
}

/// Turn a protocol error into something a person can act on. Permanent replies (5xx) are
/// `Fatal`; connection trouble and 4xx replies are left retryable.
fn explain(e: FtpError, anonymous: bool, what: &str) -> anyhow::Error {
    match e {
        FtpError::UnexpectedResponse(r) => {
            let code = r.status.code();
            let text = reply_text(&r);
            let msg = match code {
                530 if anonymous => format!(
                    "The FTP server requires a login ({text}). If the link had a password, \
                     add it again: passwords are never saved, so a download cannot resume after a restart."
                ),
                530 | 331 | 332 => format!("FTP login failed: wrong user name or password ({text})"),
                550 => format!("{what}: the file was not found or is not readable ({text})"),
                _ => format!("{what}: the server replied {code} {text}"),
            };
            if (500..600).contains(&code) {
                fatal(msg)
            } else {
                anyhow!(msg)
            }
        }
        FtpError::SecureError(s) => fatal(format!(
            "Could not establish a secure FTPS connection ({s}). The server certificate may be invalid."
        )),
        other => anyhow!("{what}: {other}"),
    }
}

#[allow(deprecated)] // ring provider without post-quantum groups is what we want for FTPS
fn tls_config() -> Arc<rustls::ClientConfig> {
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("ring supports the default TLS versions")
    .with_root_certificates(roots)
    .with_no_client_auth();
    Arc::new(cfg)
}

type Ftp = AsyncRustlsFtpStream;

/// Connect, optionally upgrade to TLS, log in, switch to binary passive mode.
async fn connect(
    t: &Target,
    creds: Option<&Creds>,
    tls: &Arc<rustls::ClientConfig>,
) -> Result<Ftp> {
    let tcp = tokio::time::timeout(
        CONNECT_TIMEOUT,
        tokio::net::TcpStream::connect((t.host.as_str(), t.port)),
    )
    .await
    .map_err(|_| anyhow!("Timed out connecting to {}:{}", t.host, t.port))?
    .map_err(|e| anyhow!("Could not connect to {}:{}: {e}", t.host, t.port))?;
    let mut ftp = tokio::time::timeout(CONNECT_TIMEOUT, Ftp::connect_with_stream(tcp))
        .await
        .map_err(|_| anyhow!("Timed out waiting for the FTP server greeting"))?
        .map_err(|e| explain(e, false, "FTP connect"))?;
    if t.tls {
        let connector = AsyncRustlsConnector::from(tokio_rustls::TlsConnector::from(tls.clone()));
        ftp = ftp
            .into_secure(connector, &t.host)
            .await
            .map_err(|e| explain(e, false, "FTPS handshake"))?;
    }
    let (user, pass) = match creds {
        Some(c) => (c.user.as_str(), c.pass.as_str()),
        None => ("anonymous", "bystro@localhost"),
    };
    ftp.login(user, pass)
        .await
        .map_err(|e| explain(e, creds.is_none(), "FTP login"))?;
    ftp.set_mode(Mode::Passive);
    ftp.transfer_type(FileType::Binary)
        .await
        .map_err(|e| explain(e, false, "Could not switch to binary mode"))?;
    Ok(ftp)
}

struct Remote {
    size: Option<u64>,
    mdtm: Option<String>,
}

/// Check that `path` is a file (not a folder) and read its size and modification time.
async fn stat(ftp: &mut Ftp, path: &str) -> Result<Remote> {
    let size = match ftp.size(path).await {
        Ok(s) => Some(s as u64),
        Err(FtpError::UnexpectedResponse(r)) if r.status.code() == 550 => {
            // Folders usually answer SIZE with 550 as well: tell the cases apart.
            if ftp.cwd(path).await.is_ok() {
                return Err(fatal(
                    "This FTP link points to a folder. Bystro downloads single files, so link to a file.",
                ));
            }
            return Err(fatal(format!(
                "File not found on the FTP server ({})",
                reply_text(&r)
            )));
        }
        // 500/502 and friends: the server has no SIZE, so the total stays unknown.
        Err(FtpError::UnexpectedResponse(_)) => None,
        Err(e) => return Err(explain(e, false, "SIZE")),
    };
    let mdtm = ftp.mdtm(path).await.ok().map(|d| d.to_string());
    Ok(Remote { size, mdtm })
}

/// Name and size for the "Add download" dialog. Credentials in the link are used for this
/// one connection only.
pub async fn fetch_meta(url: &str) -> Result<(String, u64), String> {
    let (clean, creds) = split_credentials(url);
    let t = parse_target(&clean).map_err(|e| e.to_string())?;
    let work = async {
        let mut ftp = connect(&t, creds.as_ref(), &tls_config()).await?;
        let r = stat(&mut ftp, &t.path).await;
        let _ = ftp.quit().await;
        r
    };
    let remote = tokio::time::timeout(Duration::from_secs(15), work)
        .await
        .map_err(|_| "Timed out contacting the FTP server".to_string())?
        .map_err(|e| format!("{e:#}"))?;
    Ok((t.name, remote.size.unwrap_or(0)))
}

pub async fn run(
    task: &DownloadTask,
    row: &DbDownloadItem,
    db: &Database,
    cancel: CancellationToken,
) -> Result<Outcome> {
    run_with_tls_config(task, row, db, cancel, tls_config()).await
}

/// `run` with an explicit TLS configuration (lets tests trust a self-signed certificate).
#[doc(hidden)]
pub async fn run_with_tls_config(
    task: &DownloadTask,
    row: &DbDownloadItem,
    db: &Database,
    cancel: CancellationToken,
    tls: Arc<rustls::ClientConfig>,
) -> Result<Outcome> {
    let t = parse_target(&row.url)?;
    let creds = credentials_for(&task.id);
    tokio::fs::create_dir_all(&task.temp_dir).await?;
    let part = task.part_path();

    let mut failures = 0u32;
    loop {
        if cancel.is_cancelled() {
            return Ok(Outcome::Paused);
        }
        let before = tokio::fs::metadata(&part)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        match attempt(task, row, db, &cancel, &t, creds.as_ref(), &tls).await {
            Ok(Some(outcome)) => return Ok(outcome),
            Ok(None) => unreachable!("attempt returns Some on success"),
            Err(e) if is_fatal(&e) => return Err(e),
            Err(e) => {
                let after = tokio::fs::metadata(&part)
                    .await
                    .map(|m| m.len())
                    .unwrap_or(0);
                if after > before {
                    failures = 0;
                }
                failures += 1;
                if failures > crate::tcp_worker::MAX_RETRIES {
                    return Err(e.context(format!(
                        "FTP download failed after {} retries",
                        crate::tcp_worker::MAX_RETRIES
                    )));
                }
                let delay = crate::tcp_worker::backoff(failures);
                tracing::warn!("FTP [{}] {e:#} - retry {failures} in {delay:?}", task.id);
                tokio::select! {
                    _ = cancel.cancelled() => return Ok(Outcome::Paused),
                    _ = tokio::time::sleep(delay) => {}
                }
            }
        }
    }
}

async fn persist(db: &Database, id: &str, written: u64, status: &'static str) {
    let (db, id) = (db.clone(), id.to_string());
    let r =
        tokio::task::spawn_blocking(move || db.update_segment_progress(&id, 0, written, status))
            .await;
    if let Ok(Err(e)) = r {
        tracing::warn!("Failed to persist FTP progress: {e}");
    }
}

/// One connection's worth of work: connect, stat, resume or start, stream to the `.part`
/// file, then finalize. `Ok(Some(_))` is a final outcome.
async fn attempt(
    task: &DownloadTask,
    row: &DbDownloadItem,
    db: &Database,
    cancel: &CancellationToken,
    t: &Target,
    creds: Option<&Creds>,
    tls: &Arc<rustls::ClientConfig>,
) -> Result<Option<Outcome>> {
    let part = task.part_path();
    let mut ftp = tokio::select! {
        _ = cancel.cancelled() => return Ok(Some(Outcome::Paused)),
        c = connect(t, creds, tls) => c?,
    };
    let remote = stat(&mut ftp, &t.path).await?;

    // Name: the row's name wins (the user may have edited it), else the URL's file name.
    let name = if row.name.trim().is_empty() {
        db.set_name(&task.id, &t.name)?;
        t.name.clone()
    } else {
        row.name.clone()
    };

    // Resume only when the file on the server is the one the partial data came from.
    // Re-read the row: `row` is a snapshot from when the task was spawned.
    let cur = db.get_download(&task.id)?.unwrap_or_else(|| row.clone());
    let on_disk = tokio::fs::metadata(&part)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let same_file = remote.size.is_some_and(|s| s == cur.total_size)
        && match (&remote.mdtm, &cur.etag) {
            (Some(a), Some(b)) => a == b,
            (None, None) => true,
            _ => false,
        };
    let offset = if cur.downloaded_bytes > 0 && same_file {
        on_disk.min(remote.size.unwrap_or(on_disk))
    } else {
        0
    };

    if let Some(size) = remote.size {
        ensure_free_space(size.saturating_sub(offset), available_space(&task.temp_dir))?;
        if offset == 0 {
            db.set_remote_info(&task.id, size, remote.mdtm.as_deref(), None, true)?;
            db.replace_segments(
                &task.id,
                &[SegmentRange {
                    id: 0,
                    start_byte: 0,
                    end_byte: size.saturating_sub(1),
                }],
            )?;
        }
    }

    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&part)
        .await
        .with_context(|| format!("failed to open {}", part.display()))?;
    file.set_len(offset).await?;
    file.seek(SeekFrom::Start(offset)).await?;

    let mut written = offset;
    if offset > 0 {
        ftp.resume_transfer(offset as usize)
            .await
            .map_err(|e| explain(e, false, "REST"))?;
    }
    let mut stream = tokio::select! {
        _ = cancel.cancelled() => return Ok(Some(Outcome::Paused)),
        s = tokio::time::timeout(IO_TIMEOUT, ftp.retr_as_stream(&t.path)) => s
            .map_err(|_| anyhow!("Timed out starting the transfer"))?
            .map_err(|e| explain(e, false, "Download"))?,
    };

    let mut buf = vec![0u8; 64 * 1024];
    let mut since_flush = 0u64;
    let mut last_flush = Instant::now();
    loop {
        let n = tokio::select! {
            _ = cancel.cancelled() => {
                file.flush().await.ok();
                persist(db, &task.id, written, "idle").await;
                return Ok(Some(Outcome::Paused));
            }
            r = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut buf)) => r
                .map_err(|_| anyhow!("The FTP server stopped sending data"))?
                .map_err(|e| anyhow!("Connection lost during transfer: {e}"))?,
        };
        if n == 0 {
            break;
        }
        write_limited(&task.limiter, &mut file, &buf[..n]).await?;
        written += n as u64;
        since_flush += n as u64;
        if since_flush >= FLUSH_BYTES || last_flush.elapsed() >= FLUSH_INTERVAL {
            file.flush().await?;
            persist(db, &task.id, written, "active").await;
            since_flush = 0;
            last_flush = Instant::now();
        }
    }
    file.flush().await?;
    file.sync_all().await.ok();
    drop(file);
    if let Err(e) = stream.finish().await {
        // A short transfer often shows up here (426 / 451): treat as retryable.
        return Err(explain(e, false, "Transfer did not finish cleanly"));
    }
    let _ = ftp.quit().await;

    if let Some(size) = remote.size {
        if written != size {
            // The connection ended early without an error: resume on the next attempt.
            persist(db, &task.id, written, "idle").await;
            return Err(anyhow!(
                "The server closed the connection early ({} of {})",
                human_bytes(written),
                human_bytes(size)
            ));
        }
    }
    persist(db, &task.id, written, "completed").await;

    let total = tokio::fs::metadata(&part).await?.len();
    if remote.size.is_none() {
        db.set_total_size(&task.id, total)?;
    }
    let expected = db.get_expected_sha256(&task.id)?;
    let (checksum, _) = hash_file(&part, false).await?;
    if let Some(exp) = expected
        .as_deref()
        .and_then(crate::download_engine::normalize_sha256)
    {
        if exp != checksum {
            tokio::fs::remove_file(&part).await.ok();
            db.replace_segments(&task.id, &[])?;
            return Err(fatal(format!(
                "Checksum mismatch: expected {exp}, got {checksum}. The file was discarded."
            )));
        }
    }

    tokio::fs::create_dir_all(&task.save_dir).await?;
    let dest = unique_path(&task.save_dir, &sanitize_filename(&name));
    move_file(&part, &dest).await?;
    db.set_completed(&task.id, &dest.to_string_lossy(), &checksum)?;
    db.log(&format!(
        "Download [{}] completed: {name} (SHA-256 {checksum})",
        task.id
    ))
    .ok();
    Ok(Some(Outcome::Completed))
}

/// Write `data` in slices so the speed limiter is honoured without long stalls.
async fn write_limited(
    limiter: &RateLimiter,
    file: &mut tokio::fs::File,
    data: &[u8],
) -> Result<()> {
    limiter.acquire(data.len()).await;
    file.write_all(data)
        .await
        .context("failed to write the partial file")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_are_split_off_and_decoded() {
        let (clean, c) = split_credentials("ftp://al%40x:p%3Aw@h.example:2121/a/b.iso");
        assert_eq!(clean, "ftp://h.example:2121/a/b.iso");
        let c = c.unwrap();
        assert_eq!((c.user.as_str(), c.pass.as_str()), ("al@x", "p:w"));
        assert!(!format!("{c:?}").contains("p:w"));
        assert!(split_credentials("ftp://h/a").1.is_none());
        assert_eq!(split_credentials("https://u:p@h/a").0, "https://u:p@h/a");
    }

    #[test]
    fn targets_are_validated() {
        let t = parse_target("ftps://h.example/pub/my%20file.iso").unwrap();
        assert_eq!(
            (t.port, t.tls, t.path.as_str(), t.name.as_str()),
            (21, true, "/pub/my file.iso", "my file.iso")
        );
        assert!(parse_target("ftp://h/pub/").is_err());
        assert!(parse_target("ftp://h").is_err());
        // dot segments are resolved by the URL parser and can never climb above the root
        assert_eq!(parse_target("ftp://h/a/b/../../x").unwrap().path, "/x");
        assert!(parse_target("ftp://h/a/%2e%2e/%2e%2e/x").unwrap().path == "/x");
        assert!(parse_target("ftp://h/a%0d%0aDELE%20x").is_err());
        assert!(parse_target("ftp://h/a%2fb").is_err());
    }
}
