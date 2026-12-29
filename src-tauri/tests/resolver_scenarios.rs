//! Web-page guard and yt-dlp resolver scenarios. No network and no real yt-dlp: a fake
//! `yt-dlp` shell script prints canned JSON and is selected through `BYSTRO_YTDLP`.

use bystro_desktop::download_engine::{DownloadTask, Outcome};
use bystro_desktop::sqlite_db::{Database, NewDownload};
use bytes::Bytes;
use http_body_util::Full;
use hyper::service::service_fn;
use hyper::{Method, Request, Response};
use hyper_util::rt::TokioIo;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

/// The environment is process-global, so tests that set `BYSTRO_YTDLP` take turns.
static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Clone, Debug)]
struct Req {
    method: Method,
    path: String,
    range: Option<(usize, usize)>,
    headers: HashMap<String, String>,
}

struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

type Handler = Arc<dyn Fn(&Req) -> Reply + Send + Sync>;

fn data(len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i.wrapping_mul(7) ^ (i >> 5)) as u8)
        .collect()
}

fn media(d: &[u8], req: &Req) -> Reply {
    let total = d.len();
    let mut r = Reply {
        status: 200,
        headers: vec![
            ("Accept-Ranges", "bytes".into()),
            ("Content-Type", "video/mp4".into()),
            ("ETag", "\"m1\"".into()),
        ],
        body: vec![],
    };
    if req.method == Method::HEAD {
        r.headers.push(("Content-Length", total.to_string()));
        return r;
    }
    match req.range {
        Some((a, e)) => {
            let e = e.min(total - 1);
            r.status = 206;
            r.headers
                .push(("Content-Range", format!("bytes {a}-{e}/{total}")));
            r.body = d[a..=e].to_vec();
        }
        None => r.body = d.to_vec(),
    }
    r
}

fn html(req: &Req) -> Reply {
    Reply {
        status: 200,
        headers: vec![("Content-Type", "text/html; charset=utf-8".into())],
        body: if req.method == Method::HEAD {
            vec![]
        } else {
            b"<html><body>hello</body></html>".to_vec()
        },
    }
}

async fn spawn(handler: Handler) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let handler = Arc::clone(&handler);
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<hyper::body::Incoming>| {
                    let handler = Arc::clone(&handler);
                    async move {
                        let info = Req {
                            method: req.method().clone(),
                            path: req.uri().path().to_string(),
                            range: req
                                .headers()
                                .get("range")
                                .and_then(|v| v.to_str().ok())
                                .and_then(|v| v.strip_prefix("bytes="))
                                .and_then(|v| v.split_once('-'))
                                .and_then(|(a, e)| Some((a.parse().ok()?, e.parse().ok()?))),
                            headers: req
                                .headers()
                                .iter()
                                .map(|(k, v)| {
                                    (k.as_str().to_string(), v.to_str().unwrap_or("").to_string())
                                })
                                .collect(),
                        };
                        let reply = handler(&info);
                        let mut b = Response::builder().status(reply.status);
                        for (k, v) in &reply.headers {
                            b = b.header(*k, v);
                        }
                        let body = if info.method == Method::HEAD {
                            Bytes::new()
                        } else {
                            Bytes::from(reply.body)
                        };
                        Ok::<_, std::convert::Infallible>(b.body(Full::new(body)).unwrap())
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), svc)
                    .await;
            });
        }
    });
    base
}

struct Env {
    db: Database,
    dir: PathBuf,
}

impl Env {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("bystro-rs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
        Env { db, dir }
    }
    fn add(&self, id: &str, url: &str) {
        self.db
            .insert_download(&NewDownload {
                id,
                name: "",
                url,
                total_size: 0,
                category: "other",
                priority: "normal",
                connections_count: 4,
            })
            .unwrap();
    }
    async fn run(&self, id: &str) -> anyhow::Result<Outcome> {
        DownloadTask {
            id: id.into(),
            connections_count: 4,
            temp_dir: self.dir.join("tmp"),
            save_dir: self.dir.join("dl"),
            request_context: Default::default(),
            limiter: bystro_desktop::rate_limit::RateLimiter::unlimited(),
        }
        .execute(&self.db, CancellationToken::new())
        .await
    }
    /// Write an executable fake yt-dlp that prints `stdout` (or runs `script`).
    fn fake_ytdlp(&self, script_body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = self.dir.join(format!("yt-dlp-{}", uuid::Uuid::new_v4()));
        std::fs::write(&p, format!("#!/bin/sh\n{script_body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }
    fn json_ytdlp(&self, json: &str) -> PathBuf {
        self.fake_ytdlp(&format!("cat <<'BYSTRO_EOF'\n{json}\nBYSTRO_EOF"))
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn dir_is_empty(p: &Path) -> bool {
    std::fs::read_dir(p).map_or(true, |mut d| d.next().is_none())
}

fn set_resolver(p: Option<&Path>) {
    match p {
        Some(p) => std::env::set_var("BYSTRO_YTDLP", p),
        None => std::env::set_var("BYSTRO_YTDLP", "/nonexistent/bystro-test/yt-dlp"),
    }
}

const SIZE: usize = 300 * 1024 + 11;

/// Server with a web page at /video/123 and a ranged media file at /cdn/v.mp4.
async fn site(d: Arc<Vec<u8>>, seen: Arc<Mutex<Vec<Req>>>) -> String {
    spawn(Arc::new(move |req: &Req| {
        seen.lock().unwrap().push(req.clone());
        if req.path.starts_with("/cdn/") {
            media(&d, req)
        } else {
            html(req)
        }
    }))
    .await
}

#[tokio::test]
async fn page_is_resolved_to_the_media_file_and_named_from_the_title() {
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let base = site(Arc::clone(&d), Default::default()).await;
    let env = Env::new();
    let ytdlp = env.json_ytdlp(&format!(
        r#"{{"url":"{base}/cdn/v.mp4","protocol":"https","title":"Funny cat","ext":"mp4","filesize":{SIZE}}}"#
    ));
    set_resolver(Some(&ytdlp));
    env.add("a", &format!("{base}/video/123"));

    assert_eq!(env.run("a").await.unwrap(), Outcome::Completed);
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.status, "completed");
    assert_eq!(row.name, "Funny cat.mp4");
    assert_eq!(row.url, format!("{base}/cdn/v.mp4"));
    let path = row.final_path.unwrap();
    assert!(path.ends_with("Funny cat.mp4"));
    assert_eq!(std::fs::read(path).unwrap(), *d);
}

#[tokio::test]
async fn page_without_a_resolver_fails_with_install_message_and_saves_nothing() {
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let base = site(d, Default::default()).await;
    let env = Env::new();
    set_resolver(None);
    env.add("a", &format!("{base}/video/123"));

    let err = env.run("a").await.unwrap_err();
    assert!(format!("{err:#}").contains("install yt-dlp"), "{err:#}");
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.status, "failed");
    let msg = row.error.unwrap();
    assert!(
        msg.starts_with("This link is a web page, not a file."),
        "{msg}"
    );
    assert!(row.final_path.is_none());
    assert!(dir_is_empty(&env.dir.join("dl")));
    assert!(dir_is_empty(&env.dir.join("tmp")));
}

#[tokio::test]
async fn attachment_with_html_content_type_is_still_saved() {
    let _g = ENV_LOCK.lock().await;
    let base = spawn(Arc::new(|req: &Req| {
        let mut r = html(req);
        r.headers.push((
            "Content-Disposition",
            "attachment; filename=\"page.bin\"".into(),
        ));
        r
    }))
    .await;
    let env = Env::new();
    set_resolver(None);
    env.add("a", &format!("{base}/download?id=1"));
    assert_eq!(env.run("a").await.unwrap(), Outcome::Completed);
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.name, "page.bin");
    assert!(std::fs::read(row.final_path.unwrap())
        .unwrap()
        .starts_with(b"<html>"));
}

#[tokio::test]
async fn a_dot_html_url_is_still_saved() {
    let _g = ENV_LOCK.lock().await;
    let base = spawn(Arc::new(|req: &Req| html(req))).await;
    let env = Env::new();
    set_resolver(None);
    env.add("a", &format!("{base}/docs/index.html"));
    assert_eq!(env.run("a").await.unwrap(), Outcome::Completed);
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.name, "index.html");
    assert!(row.final_path.is_some());
}

async fn failing_case(json_or_script: &str, is_script: bool) -> String {
    let d = Arc::new(data(SIZE));
    let base = site(d, Default::default()).await;
    let env = Env::new();
    let y = if is_script {
        env.fake_ytdlp(json_or_script)
    } else {
        env.json_ytdlp(json_or_script)
    };
    set_resolver(Some(&y));
    env.add("a", &format!("{base}/video/123"));
    let err = env.run("a").await.unwrap_err();
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.status, "failed");
    assert!(dir_is_empty(&env.dir.join("dl")));
    let msg = row.error.unwrap();
    assert_eq!(msg, format!("{err:#}"));
    msg
}

#[tokio::test]
async fn hls_only_result_is_handed_to_ytdlp_as_the_downloader() {
    // Streaming-only pages are no longer refused: the row becomes an External download and
    // yt-dlp itself runs. This fake yt-dlp prints the -J JSON for every call and writes no
    // file, so the run ends with "produced no file"; the real flow is in external_tools.rs.
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let base = site(d, Default::default()).await;
    let env = Env::new();
    let y = env.json_ytdlp(
        r#"{"url":"https://cdn.example/v.m3u8","protocol":"m3u8_native","title":"t","ext":"mp4"}"#,
    );
    set_resolver(Some(&y));
    env.add("a", &format!("{base}/video/123"));
    let err = env.run("a").await.unwrap_err();
    assert!(format!("{err:#}").contains("produced no file"), "{err:#}");
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.kind, "external");
    assert_eq!(row.name, "t.mp4");
    assert!(dir_is_empty(&env.dir.join("dl")));
}

#[tokio::test]
async fn garbage_json_is_a_clear_error() {
    let _g = ENV_LOCK.lock().await;
    let msg = failing_case("this is not json", false).await;
    assert!(msg.contains("web page"), "{msg}");
    assert!(msg.contains("yt-dlp said"), "{msg}");
}

#[tokio::test]
async fn resolver_failure_includes_a_short_error_only() {
    let _g = ENV_LOCK.lock().await;
    let long = "E".repeat(2000);
    let msg = failing_case(
        &format!("echo 'noise line' >&2; echo 'ERROR: Unsupported URL {long}' >&2; exit 1"),
        true,
    )
    .await;
    assert!(msg.contains("ERROR: Unsupported URL"), "{msg}");
    assert!(!msg.contains("noise line"));
    assert!(msg.len() < 700, "{}", msg.len());
}

#[tokio::test]
async fn resolver_timeout_is_a_clear_error() {
    let _g = ENV_LOCK.lock().await;
    std::env::set_var("BYSTRO_YTDLP_TIMEOUT_SECS", "1");
    let started = std::time::Instant::now();
    let msg = failing_case("exec sleep 30", true).await;
    std::env::remove_var("BYSTRO_YTDLP_TIMEOUT_SECS");
    assert!(msg.contains("timed out"), "{msg}");
    assert!(started.elapsed().as_secs() < 20);
}

#[tokio::test]
async fn hostile_title_is_sanitized_to_a_safe_name() {
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let base = site(Arc::clone(&d), Default::default()).await;
    let env = Env::new();
    let y = env.json_ytdlp(&format!(
        r#"{{"url":"{base}/cdn/v.mp4","protocol":"https","title":"../../x","ext":"mp4"}}"#
    ));
    set_resolver(Some(&y));
    env.add("a", &format!("{base}/video/9"));
    env.run("a").await.unwrap();
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.name, "x.mp4");
    let final_path = PathBuf::from(row.final_path.unwrap());
    assert_eq!(final_path.parent().unwrap(), env.dir.join("dl"));
    assert_eq!(std::fs::read(final_path).unwrap(), *d);
}

#[tokio::test]
async fn resolver_headers_are_sent_and_unknown_ones_dropped() {
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let seen: Arc<Mutex<Vec<Req>>> = Default::default();
    let base = site(Arc::clone(&d), Arc::clone(&seen)).await;
    let env = Env::new();
    let y = env.json_ytdlp(&format!(
        r#"{{"url":"{base}/cdn/v.mp4","protocol":"https","title":"v","ext":"mp4",
        "http_headers":{{"User-Agent":"FakeAgent/9","Referer":"https://site.example/","Cookie":"s=1","X-Evil":"nope"}}}}"#
    ));
    set_resolver(Some(&y));
    env.add("a", &format!("{base}/video/1"));
    env.run("a").await.unwrap();

    let seen = seen.lock().unwrap();
    let media_reqs: Vec<_> = seen
        .iter()
        .filter(|r| r.path.starts_with("/cdn/"))
        .collect();
    assert!(media_reqs.len() >= 2);
    for r in media_reqs {
        assert_eq!(
            r.headers.get("user-agent").map(String::as_str),
            Some("FakeAgent/9")
        );
        assert_eq!(
            r.headers.get("referer").map(String::as_str),
            Some("https://site.example/")
        );
        assert_eq!(r.headers.get("cookie").map(String::as_str), Some("s=1"));
        assert!(!r.headers.contains_key("x-evil"));
    }
}

#[tokio::test]
async fn fetch_meta_reports_the_real_video_via_the_resolver() {
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let base = site(d, Default::default()).await;
    let env = Env::new();
    let y = env.json_ytdlp(&format!(
        r#"{{"url":"{base}/cdn/v.mp4","protocol":"https","title":"Clip","ext":"mp4"}}"#
    ));
    set_resolver(Some(&y));
    let m = bystro_desktop::meta::fetch_meta(&format!("{base}/video/123"))
        .await
        .unwrap();
    assert_eq!(m.name, "Clip.mp4");
    assert_eq!(m.size, SIZE as u64);
    assert!(m.via_resolver && m.supports_range);
    assert_eq!(m.category, "videos");

    set_resolver(None);
    let err = bystro_desktop::meta::fetch_meta(&format!("{base}/video/123"))
        .await
        .unwrap_err();
    assert!(err.contains("install yt-dlp"), "{err}");

    // a plain file is untouched
    let m = bystro_desktop::meta::fetch_meta(&format!("{base}/cdn/v.mp4"))
        .await
        .unwrap();
    assert!(!m.via_resolver);
    assert_eq!(m.name, "v.mp4");
}

/// Like TikTok: every non-browser request to the page is refused with 403, the media is fine.
async fn refusing_site(d: Arc<Vec<u8>>) -> String {
    spawn(Arc::new(move |req: &Req| {
        if req.path.starts_with("/cdn/") {
            media(&d, req)
        } else {
            Reply {
                status: 403,
                headers: vec![("Content-Type", "text/plain".into())],
                body: b"forbidden".to_vec(),
            }
        }
    }))
    .await
}

#[tokio::test]
async fn a_page_the_server_refuses_with_403_is_still_resolved_by_ytdlp() {
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let base = refusing_site(Arc::clone(&d)).await;
    let env = Env::new();
    let y = env.json_ytdlp(&format!(
        r#"{{"url":"{base}/cdn/v.mp4","protocol":"https","title":"Refused page","ext":"mp4","filesize":{SIZE}}}"#
    ));
    set_resolver(Some(&y));

    // the Add dialog lookup
    let m = bystro_desktop::meta::fetch_meta(&format!("{base}/@user/video/1"))
        .await
        .unwrap();
    assert_eq!(m.name, "Refused page.mp4");
    assert!(m.via_resolver);

    // the download itself
    env.add("r", &format!("{base}/@user/video/1"));
    assert_eq!(env.run("r").await.unwrap(), Outcome::Completed);
    let row = env.db.get_download("r").unwrap().unwrap();
    assert_eq!(row.name, "Refused page.mp4");
    assert_eq!(std::fs::read(row.final_path.unwrap()).unwrap(), *d);
}

#[tokio::test]
async fn a_refused_page_with_no_resolver_reports_both_reasons() {
    let _g = ENV_LOCK.lock().await;
    let base = refusing_site(Arc::new(data(SIZE))).await;
    let env = Env::new();
    set_resolver(None);

    let err = bystro_desktop::meta::fetch_meta(&format!("{base}/@user/video/1"))
        .await
        .unwrap_err();
    assert!(err.contains("install yt-dlp"), "{err}");
    assert!(err.contains("HTTP 403"), "{err}");

    env.add("f", &format!("{base}/@user/video/1"));
    assert!(env.run("f").await.is_err());
    let row = env.db.get_download("f").unwrap().unwrap();
    assert_eq!(row.status, "failed");
    let msg = row.error.unwrap();
    assert!(
        msg.contains("install yt-dlp") && msg.contains("HTTP 403"),
        "{msg}"
    );
    assert!(dir_is_empty(&env.dir.join("dl")));
}

/// TikTok-style: the page is refused (403) AND the resolved media link is refused for anyone but
/// yt-dlp's own session. The lookup must still succeed (yt-dlp will download it), not error.
#[tokio::test]
async fn a_media_link_only_ytdlp_can_fetch_still_looks_up_fine() {
    let _g = ENV_LOCK.lock().await;
    let base = spawn(Arc::new(|_: &Req| Reply {
        status: 403,
        headers: vec![("Content-Type", "text/plain".into())],
        body: b"forbidden".to_vec(),
    }))
    .await;
    let env = Env::new();
    let y = env.json_ytdlp(&format!(
        r#"{{"url":"{base}/cdn/v.mp4","protocol":"https","title":"Locked clip","ext":"mp4","filesize":{SIZE}}}"#
    ));
    set_resolver(Some(&y));
    let m = bystro_desktop::meta::fetch_meta(&format!("{base}/@user/video/9"))
        .await
        .unwrap();
    assert_eq!(m.name, "Locked clip.mp4");
    assert_eq!(m.size, SIZE as u64);
    assert!(m.via_resolver && !m.supports_range);
    assert_eq!(m.category, "videos");
}
