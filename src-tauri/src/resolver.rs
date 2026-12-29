// Web-page guard and video-page resolver.
//
// A URL that answers with an HTML page is a web page, not a file. Saving it as the "download"
// is never what the user wants, so the engine refuses it. When the external `yt-dlp` program
// is installed it is asked to find the real media file behind the page (TikTok, YouTube...).
//
// yt-dlp is run without a shell, with the URL after `--`, under a timeout, and killed if the
// future is dropped. Its JSON output is untrusted: the URL is re-validated, the file name is
// sanitized and only a few request headers are accepted.

use crate::download_engine::RequestContext;
use crate::security::{sanitize_filename, validate_url};
use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration;
use tokio::process::Command;

pub const HLS_MESSAGE: &str =
    "this site only offers streaming (HLS/DASH) formats, which Bystro cannot download yet";

const PAGE_MESSAGE: &str = "This link is a web page, not a file. To download videos from sites like TikTok or YouTube, install yt-dlp (https://github.com/yt-dlp/yt-dlp) and try again.";

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
const FORMAT_SELECTOR: &str =
    "best[protocol^=http][vcodec!=none][acodec!=none]/best[protocol^=http]";

/// A direct media file found behind a web page.
#[derive(Debug, Clone)]
pub struct Resolved {
    pub url: String,
    /// Sanitized `<title>.<ext>`.
    pub name: String,
    pub size: Option<u64>,
    /// Only User-Agent, Referer and Cookie are ever carried over.
    pub headers: RequestContext,
}

#[derive(Debug)]
pub enum ResolveError {
    NotInstalled,
    Failed(String),
}

impl ResolveError {
    /// The message shown to the user when a download of a web page cannot proceed.
    pub fn user_message(&self) -> String {
        match self {
            ResolveError::NotInstalled => PAGE_MESSAGE.to_string(),
            ResolveError::Failed(d) => format!("{PAGE_MESSAGE} (yt-dlp said: {d})"),
        }
    }
}

/// The text shown when a link is a web page and no resolver is installed.
pub fn page_message() -> &'static str {
    PAGE_MESSAGE
}

/// Is this response a web page rather than a file? True for `text/html` or XHTML without a
/// `Content-Disposition: attachment` and with a file name that does not end in .html/.htm/.xhtml.
pub fn is_web_page(
    content_type: Option<&str>,
    content_disposition: Option<&str>,
    file_name: &str,
) -> bool {
    let ct = content_type
        .and_then(|c| c.split(';').next())
        .map(|c| c.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if ct != "text/html" && ct != "application/xhtml+xml" {
        return false;
    }
    if content_disposition.is_some_and(|d| {
        d.trim_start()
            .to_ascii_lowercase()
            .starts_with("attachment")
    }) {
        return false;
    }
    let lower = file_name.to_ascii_lowercase();
    !(lower.ends_with(".html") || lower.ends_with(".htm") || lower.ends_with(".xhtml"))
}

fn timeout() -> Duration {
    // Test knob; the shipped value is 60 s.
    std::env::var("BYSTRO_YTDLP_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_TIMEOUT)
}

pub(crate) fn candidates() -> Vec<PathBuf> {
    if let Some(p) = std::env::var_os("BYSTRO_YTDLP").filter(|p| !p.is_empty()) {
        return vec![PathBuf::from(p)];
    }
    let mut v = vec![PathBuf::from("yt-dlp")];
    if let Some(home) = std::env::var_os("HOME") {
        v.push(PathBuf::from(home).join(".local/bin/yt-dlp"));
    }
    v
}

fn short(s: &str) -> String {
    let one_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() > 300 {
        let cut: String = one_line.chars().take(300).collect();
        format!("{cut}...")
    } else {
        one_line
    }
}

/// Resolve a web page URL to a direct media file with yt-dlp.
pub async fn resolve(page_url: &str) -> Result<Resolved, ResolveError> {
    for bin in candidates() {
        match run(&bin, page_url, timeout(), true).await {
            Err(RunError::Missing) => continue,
            Err(RunError::Other(m)) => return Err(ResolveError::Failed(m)),
            Ok(stdout) => return parse_ytdlp_json(&stdout),
        }
    }
    Err(ResolveError::NotInstalled)
}

/// What a web page offers.
#[derive(Debug)]
pub enum Media {
    /// One progressive file Bystro's range engine can download.
    Direct(Resolved),
    /// Only HLS/DASH (or separate streams) exist: yt-dlp itself must do the download.
    Streaming { title: String },
}

/// Like `resolve`, but a page that only offers streaming formats is not an error: it is
/// reported as `Media::Streaming` so the caller can hand the page to yt-dlp as downloader.
pub async fn resolve_media(page_url: &str) -> Result<Media, ResolveError> {
    for bin in candidates() {
        let first = match run(&bin, page_url, timeout(), true).await {
            Err(RunError::Missing) => continue,
            Ok(stdout) => parse_ytdlp_json(&stdout).map_err(|e| (e, stdout)),
            Err(RunError::Other(m)) => Err((ResolveError::Failed(m), Vec::new())),
        };
        let (err, stdout) = match first {
            Ok(r) => return Ok(Media::Direct(r)),
            Err(x) => x,
        };
        let streaming_only = match &err {
            ResolveError::Failed(m) => m == HLS_MESSAGE || m.contains("format is not available"),
            ResolveError::NotInstalled => false,
        };
        if !streaming_only {
            return Err(err);
        }
        // Ask again without the progressive-only selector to learn the title.
        let json = if stdout.is_empty() {
            match run(&bin, page_url, timeout(), false).await {
                Ok(j) => j,
                Err(RunError::Other(m)) => return Err(ResolveError::Failed(m)),
                Err(RunError::Missing) => continue,
            }
        } else {
            stdout
        };
        return streaming_title(&json).map(|title| Media::Streaming { title });
    }
    Err(ResolveError::NotInstalled)
}

/// The title from `yt-dlp -J` output, when the page has something downloadable.
pub fn streaming_title(stdout: &[u8]) -> Result<String, ResolveError> {
    let root: Value = serde_json::from_slice(stdout)
        .map_err(|_| ResolveError::Failed("it returned output Bystro cannot read".into()))?;
    let v = root
        .get("entries")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .unwrap_or(&root);
    if v.get("formats").and_then(Value::as_array).is_none() && str_field(v, "url").is_none() {
        return Err(ResolveError::Failed(
            "it did not find a downloadable file".into(),
        ));
    }
    Ok(str_field(v, "title").unwrap_or("video").to_string())
}

/// Is this response a streaming manifest (HLS `.m3u8` or DASH `.mpd`) rather than a file?
pub fn is_stream_manifest(content_type: Option<&str>, url: &str) -> bool {
    let ct = content_type
        .and_then(|c| c.split(';').next())
        .map(|c| c.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if ct.contains("mpegurl") || ct == "application/dash+xml" {
        return true;
    }
    reqwest::Url::parse(url).is_ok_and(|u| {
        let p = u.path().to_ascii_lowercase();
        p.ends_with(".m3u8") || p.ends_with(".mpd")
    })
}

enum RunError {
    Missing,
    Other(String),
}

async fn run(
    bin: &PathBuf,
    page_url: &str,
    limit: Duration,
    with_selector: bool,
) -> Result<Vec<u8>, RunError> {
    let mut cmd = Command::new(bin);
    cmd.args([
        "--ignore-config",
        "--no-playlist",
        "--no-warnings",
        "--no-progress",
        "-J",
    ]);
    if with_selector {
        cmd.args(["-f", FORMAT_SELECTOR]);
    }
    let child = cmd
        .args(["--", page_url])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let child = match child {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(RunError::Missing),
        Err(e) => return Err(RunError::Other(format!("could not start yt-dlp: {e}"))),
    };
    let out = match tokio::time::timeout(limit, child.wait_with_output()).await {
        Err(_) => {
            // the dropped future kills the child
            return Err(RunError::Other(format!(
                "timed out after {} seconds",
                limit.as_secs()
            )));
        }
        Ok(Err(e)) => return Err(RunError::Other(format!("could not run yt-dlp: {e}"))),
        Ok(Ok(o)) => o,
    };
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("it exited with an error");
        return Err(RunError::Other(short(line)));
    }
    if out.stdout.len() > MAX_OUTPUT_BYTES {
        return Err(RunError::Other("output was unexpectedly large".into()));
    }
    Ok(out.stdout)
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn header_ci<'a>(map: &'a serde_json::Map<String, Value>, name: &str) -> Option<&'a str> {
    map.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .and_then(|(_, v)| v.as_str())
}

const MAX_COOKIE_LEN: usize = 8192;

/// yt-dlp's `cookies` field is a flattened list of Set-Cookie lines
/// (`a=1; Domain=.x.com; Path=/; Secure; Expires=..; b=2; Domain=...`). A `Cookie` request header
/// must carry only the `name=value` pairs, so drop the attributes.
fn cookie_header_from_ytdlp(raw: &str) -> Option<String> {
    const ATTRIBUTES: [&str; 8] = [
        "domain",
        "path",
        "secure",
        "expires",
        "max-age",
        "httponly",
        "samesite",
        "partitioned",
    ];
    let pairs: Vec<&str> = raw
        .split(';')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .filter(|t| {
            let name = t
                .split('=')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            t.contains('=') && !ATTRIBUTES.contains(&name.as_str())
        })
        .collect();
    (!pairs.is_empty()).then(|| pairs.join("; "))
}

/// Parse the output of `yt-dlp -J` for a single video.
pub fn parse_ytdlp_json(stdout: &[u8]) -> Result<Resolved, ResolveError> {
    let bad = |m: &str| ResolveError::Failed(m.to_string());
    let root: Value =
        serde_json::from_slice(stdout).map_err(|_| bad("it returned output Bystro cannot read"))?;
    // With --no-playlist a single video is the top level; tolerate a one-entry wrapper.
    let v = if str_field(&root, "url").is_none() {
        root.get("entries")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .unwrap_or(&root)
    } else {
        &root
    };
    let url = str_field(v, "url").ok_or_else(|| bad("it did not find a downloadable file"))?;

    let protocol = str_field(v, "protocol").map(str::to_ascii_lowercase);
    let proto_ok = match protocol.as_deref() {
        Some(p) => p == "http" || p == "https",
        None => url.starts_with("http://") || url.starts_with("https://"),
    };
    if !proto_ok {
        return Err(ResolveError::Failed(HLS_MESSAGE.to_string()));
    }
    let parsed = validate_url(url).map_err(ResolveError::Failed)?;

    let ext = str_field(v, "ext").unwrap_or("mp4");
    let title = str_field(v, "title").unwrap_or("video");
    let name = sanitize_filename(&format!("{title}.{ext}"));

    let size = ["filesize", "filesize_approx"].iter().find_map(|k| {
        let n = v.get(*k)?;
        n.as_u64()
            .or_else(|| n.as_f64().filter(|f| *f > 0.0).map(|f| f as u64))
            .filter(|n| *n > 0)
    });

    let mut headers = RequestContext::default();
    if let Some(h) = v.get("http_headers").and_then(Value::as_object) {
        headers.user_agent = header_ci(h, "user-agent").map(str::to_string);
        headers.referer = header_ci(h, "referer").map(str::to_string);
        headers.cookie = header_ci(h, "cookie").map(str::to_string);
    }
    // Sites like TikTok refuse the media file without the cookies yt-dlp collected from the page.
    // yt-dlp reports them in a separate `cookies` field ("a=1; b=2"), not in `http_headers`.
    if headers.cookie.is_none() {
        headers.cookie = str_field(v, "cookies")
            .filter(|c| c.len() <= MAX_COOKIE_LEN && !c.contains(['\r', '\n', '\0']))
            .and_then(cookie_header_from_ytdlp);
    }
    Ok(Resolved {
        url: parsed.to_string(),
        name,
        size,
        headers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Output captured from a real `yt-dlp -J` run (archive.org, 2026.10.21), trimmed to the
    /// fields Bystro reads, so a change in yt-dlp's format shows up here.
    #[test]
    fn parses_real_ytdlp_output() {
        let raw = include_bytes!("../tests/fixtures/ytdlp_real_archive_org.json");
        let r = parse_ytdlp_json(raw).expect("real yt-dlp output parses");
        assert!(r.url.starts_with("https://archive.org/download/"));
        assert_eq!(r.name, "Big Buck Bunny.avi");
        assert_eq!(r.size, Some(332_243_668));
        assert!(r.headers.user_agent.is_some());
    }

    /// Real `yt-dlp -J` output for a TikTok video (trimmed, cookie values replaced). TikTok's
    /// media server answers 403 unless the `cookies` field is sent with the request.
    #[test]
    fn tiktok_cookies_field_becomes_the_cookie_header() {
        let raw = include_bytes!("../tests/fixtures/ytdlp_real_tiktok_trimmed.json");
        let r = parse_ytdlp_json(raw).expect("real tiktok output parses");
        assert!(r.url.contains("tiktok"));
        let c = r.headers.cookie.expect("cookies must be forwarded");
        assert!(c.contains("ttwid=REDACTED"), "{c}");
        // only name=value pairs: Set-Cookie attributes must not leak into the Cookie header
        for attr in ["Domain", "Path", "Secure", "Expires"] {
            assert!(!c.contains(attr), "{attr} leaked into {c}");
        }
        assert!(c.contains("tt_csrf_token=REDACTED"), "{c}");
        assert!(r.headers.referer.is_some());
    }

    #[test]
    fn set_cookie_style_list_keeps_only_the_pairs() {
        assert_eq!(
            cookie_header_from_ytdlp(
                "a=1; Domain=.x.com; Path=/; Secure; Expires=99; b=\"q+r=\"; Domain=.x.com; HttpOnly"
            )
            .as_deref(),
            Some("a=1; b=\"q+r=\"")
        );
        assert_eq!(cookie_header_from_ytdlp("Secure; Path=/"), None);
    }

    #[test]
    fn cookies_with_line_breaks_are_dropped() {
        let raw = br#"{"url":"https://cdn.example/v.mp4","protocol":"https","title":"t","ext":"mp4","cookies":"a=1\r\nX-Evil: 1"}"#;
        assert!(parse_ytdlp_json(raw).unwrap().headers.cookie.is_none());
    }

    #[test]
    fn page_detection() {
        assert!(is_web_page(Some("text/html; charset=utf-8"), None, "123"));
        assert!(is_web_page(Some("application/xhtml+xml"), None, "x"));
        assert!(!is_web_page(Some("video/mp4"), None, "x"));
        assert!(!is_web_page(None, None, "x"));
        assert!(!is_web_page(
            Some("text/html"),
            Some("attachment; filename=a.bin"),
            "a.bin"
        ));
        assert!(!is_web_page(Some("text/html"), None, "Index.HTML"));
        assert!(!is_web_page(Some("text/html"), None, "a.htm"));
        assert!(!is_web_page(Some("text/html"), None, "a.xhtml"));
        // inline is not attachment
        assert!(is_web_page(Some("text/html"), Some("inline"), "watch"));
    }

    #[test]
    fn parses_a_direct_video() {
        let j = br#"{"url":"https://cdn.example.com/v.mp4","protocol":"https","title":"My clip","ext":"mp4",
            "filesize":12345,"http_headers":{"User-Agent":"UA/1","Referer":"https://t.example/","Cookie":"a=b","Accept":"x","X-Evil":"y"}}"#;
        let r = parse_ytdlp_json(j).unwrap();
        assert_eq!(r.url, "https://cdn.example.com/v.mp4");
        assert_eq!(r.name, "My clip.mp4");
        assert_eq!(r.size, Some(12345));
        assert_eq!(r.headers.user_agent.as_deref(), Some("UA/1"));
        assert_eq!(r.headers.referer.as_deref(), Some("https://t.example/"));
        assert_eq!(r.headers.cookie.as_deref(), Some("a=b"));
    }

    #[test]
    fn approx_size_and_missing_fields() {
        let j = br#"{"url":"http://h/v","filesize_approx":99.5}"#;
        let r = parse_ytdlp_json(j).unwrap();
        assert_eq!(r.size, Some(99));
        assert_eq!(r.name, "video.mp4");
        assert!(r.headers.is_empty());
    }

    #[test]
    fn hostile_title_is_sanitized() {
        let j = br#"{"url":"https://h/v","title":"../../x","ext":"mp4"}"#;
        assert_eq!(parse_ytdlp_json(j).unwrap().name, "x.mp4");
    }

    #[test]
    fn streaming_formats_are_rejected() {
        for p in ["m3u8_native", "m3u8", "http_dash_segments", "rtmp"] {
            let j = format!(r#"{{"url":"https://h/v.m3u8","protocol":"{p}"}}"#);
            match parse_ytdlp_json(j.as_bytes()) {
                Err(ResolveError::Failed(m)) => assert_eq!(m, HLS_MESSAGE),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn garbage_and_bad_urls_are_errors() {
        assert!(matches!(
            parse_ytdlp_json(b"not json"),
            Err(ResolveError::Failed(_))
        ));
        assert!(matches!(
            parse_ytdlp_json(b"{}"),
            Err(ResolveError::Failed(_))
        ));
        assert!(matches!(
            parse_ytdlp_json(br#"{"url":"file:///etc/passwd"}"#),
            Err(ResolveError::Failed(_))
        ));
    }

    #[test]
    fn long_errors_are_truncated() {
        let s = short(&"x".repeat(1000));
        assert!(s.chars().count() <= 303);
    }
}
