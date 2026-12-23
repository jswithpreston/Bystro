// End-to-end engine tests against a local HTTP fixture server.

use bystro_desktop::download_engine::{DownloadTask, Outcome};
use bystro_desktop::download_manager::DownloadManager;
use bystro_desktop::sqlite_db::{Database, NewDownload};
use bytes::Bytes;
use http_body_util::{combinators::BoxBody, BodyExt, Full, StreamBody};
use hyper::body::Frame;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use sha2::{Digest, Sha256};
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

type Body = BoxBody<Bytes, Infallible>;

struct Fixture {
    url: String,
    /// `start` offsets of every ranged GET the server saw.
    range_starts: Arc<Mutex<Vec<u64>>>,
    /// `Cookie | Referer | User-Agent` of every request the server saw.
    seen_ctx: Arc<Mutex<Vec<String>>>,
}

fn test_data(len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i.wrapping_mul(31) ^ (i >> 8)) as u8)
        .collect()
}

fn sha(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn stream_body(data: Arc<Vec<u8>>, from: usize, to_incl: usize, delay_ms: u64) -> Body {
    const CHUNK: usize = 64 * 1024;
    let stream = futures_util::stream::unfold(from, move |pos| {
        let data = Arc::clone(&data);
        async move {
            if pos > to_incl {
                return None;
            }
            if delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            let end = (pos + CHUNK - 1).min(to_incl);
            let chunk = Bytes::copy_from_slice(&data[pos..=end]);
            Some((Ok::<_, Infallible>(Frame::data(chunk)), end + 1))
        }
    });
    StreamBody::new(stream).boxed()
}

async fn spawn_server(data: Vec<u8>, ranges: bool, delay_ms: u64) -> Fixture {
    let data = Arc::new(data);
    let range_starts = Arc::new(Mutex::new(Vec::new()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/file.bin", listener.local_addr().unwrap());
    let log = Arc::clone(&range_starts);
    let seen_ctx = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&seen_ctx);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let data = Arc::clone(&data);
            let log = Arc::clone(&log);
            let seen = Arc::clone(&seen);
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<hyper::body::Incoming>| {
                    let data = Arc::clone(&data);
                    let log = Arc::clone(&log);
                    let seen = Arc::clone(&seen);
                    async move {
                        let h = |n: &str| {
                            req.headers()
                                .get(n)
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or("-")
                                .to_string()
                        };
                        seen.lock().unwrap().push(format!(
                            "{}|{}|{}",
                            h("cookie"),
                            h("referer"),
                            h("user-agent")
                        ));
                        let total = data.len();
                        let mut b = Response::builder().header("ETag", "\"v1\"");
                        if ranges {
                            b = b.header("Accept-Ranges", "bytes");
                        }
                        if req.method() == Method::HEAD {
                            let r = b
                                .header("Content-Length", total)
                                .body(Full::new(Bytes::new()).boxed())
                                .unwrap();
                            return Ok::<_, Infallible>(r);
                        }
                        let range = req
                            .headers()
                            .get("Range")
                            .and_then(|v| v.to_str().ok())
                            .and_then(|v| v.strip_prefix("bytes="))
                            .and_then(|v| v.split_once('-'))
                            .and_then(|(a, e)| {
                                Some((a.parse::<usize>().ok()?, e.parse::<usize>().ok()?))
                            });
                        match range {
                            Some((a, e)) if ranges => {
                                log.lock().unwrap().push(a as u64);
                                let e = e.min(total - 1);
                                Ok(b.status(StatusCode::PARTIAL_CONTENT)
                                    .header("Content-Range", format!("bytes {a}-{e}/{total}"))
                                    .header("Content-Length", e - a + 1)
                                    .body(stream_body(data, a, e, delay_ms))
                                    .unwrap())
                            }
                            _ => Ok(b
                                .header("Content-Length", total)
                                .body(stream_body(data, 0, total - 1, delay_ms))
                                .unwrap()),
                        }
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), svc)
                    .await;
            });
        }
    });
    Fixture {
        url,
        range_starts,
        seen_ctx,
    }
}

struct Env {
    db: Database,
    dir: PathBuf,
}

impl Env {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("bystro-it-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
        Env { db, dir }
    }
    fn add(&self, id: &str, url: &str) {
        self.db
            .insert_download(&NewDownload {
                id,
                name: "out.bin",
                url,
                total_size: 0,
                category: "other",
                priority: "normal",
                connections_count: 4,
            })
            .unwrap();
    }
    fn task(&self, id: &str) -> DownloadTask {
        DownloadTask {
            id: id.into(),
            connections_count: 4,
            temp_dir: self.dir.join("tmp"),
            save_dir: self.dir.join("dl"),
            request_context: Default::default(),
            limiter: bystro_desktop::rate_limit::RateLimiter::unlimited(),
        }
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test]
async fn multi_segment_download_matches_hash() {
    let data = test_data(4 * 1024 * 1024 + 17);
    let fx = spawn_server(data.clone(), true, 0).await;
    let env = Env::new();
    env.add("a", &fx.url);

    let out = env
        .task("a")
        .execute(&env.db, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(out, Outcome::Completed);

    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.status, "completed");
    assert_eq!(
        row.total_size,
        data.len() as u64,
        "size must come from the server"
    );
    assert_eq!(row.checksum.as_deref(), Some(sha(&data).as_str()));
    let on_disk = std::fs::read(row.final_path.unwrap()).unwrap();
    assert_eq!(on_disk, data);
    assert!(
        fx.range_starts.lock().unwrap().len() >= 4,
        "expected parallel ranged requests"
    );
    assert_eq!(env.db.get_segments("a").unwrap().len(), 4);
}

#[tokio::test]
async fn server_without_range_support_falls_back_to_single_stream() {
    let data = test_data(3 * 1024 * 1024 + 5);
    let fx = spawn_server(data.clone(), false, 0).await;
    let env = Env::new();
    env.add("a", &fx.url);

    let out = env
        .task("a")
        .execute(&env.db, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(out, Outcome::Completed);
    let row = env.db.get_download("a").unwrap().unwrap();
    assert!(!row.accept_ranges);
    assert_eq!(std::fs::read(row.final_path.unwrap()).unwrap(), data);
    assert_eq!(env.db.get_segments("a").unwrap().len(), 1);
}

#[tokio::test]
async fn pause_persists_progress_and_resume_continues_mid_segment() {
    let data = test_data(4 * 1024 * 1024 + 17);
    let fx = spawn_server(data.clone(), true, 20).await;
    let env = Env::new();
    env.add("a", &fx.url);

    let cancel = CancellationToken::new();
    let db = env.db.clone();
    let task = env.task("a");
    let token = cancel.clone();
    let first = tokio::spawn(async move { task.execute(&db, token).await });

    // wait until some bytes are persisted, then pause
    let mut waited = 0;
    while env.db.get_download("a").unwrap().unwrap().downloaded_bytes == 0 {
        tokio::time::sleep(Duration::from_millis(20)).await;
        waited += 1;
        assert!(waited < 500, "no progress was ever persisted");
    }
    cancel.cancel();
    assert_eq!(first.await.unwrap().unwrap(), Outcome::Paused);

    let partial = env.db.get_download("a").unwrap().unwrap().downloaded_bytes;
    assert!(
        partial > 0 && partial < data.len() as u64,
        "partial = {partial}"
    );
    let seen_before = fx.range_starts.lock().unwrap().len();

    let out = env
        .task("a")
        .execute(&env.db, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(out, Outcome::Completed);

    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(std::fs::read(row.final_path.unwrap()).unwrap(), data);

    let starts = fx.range_starts.lock().unwrap().clone();
    let initial: Vec<u64> = starts[..4].to_vec();
    assert!(
        starts[seen_before..].iter().any(|s| !initial.contains(s)),
        "resume should request from mid-segment offsets, got {:?} vs initial {:?}",
        &starts[seen_before..],
        initial
    );
}

#[tokio::test]
async fn failures_are_recorded_instead_of_hanging_in_downloading() {
    let env = Env::new();
    // nothing listens on port 1
    env.add("a", "http://127.0.0.1:1/file.bin");
    let manager = DownloadManager::new(env.db.clone(), env.dir.join("tmp"), env.dir.join("dl"));
    manager.start("a").unwrap();

    let mut waited = 0;
    loop {
        let row = env.db.get_download("a").unwrap().unwrap();
        if row.status == "failed" {
            assert!(row.error.is_some_and(|e| !e.is_empty()));
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        waited += 1;
        assert!(
            waited < 200,
            "download never reached failed state: {}",
            row.status
        );
    }
    assert!(!manager.is_running("a"));
}

#[tokio::test]
async fn browser_cookies_and_referrer_are_sent_on_every_request() {
    let data = test_data(2 * 1024 * 1024 + 3);
    let fx = spawn_server(data.clone(), true, 0).await;
    let env = Env::new();
    env.add("a", &fx.url);
    let mut task = env.task("a");
    task.request_context = bystro_desktop::download_engine::RequestContext {
        cookie: Some("sid=abc123; theme=dark".into()),
        referer: Some("https://example.org/page".into()),
        user_agent: Some("TestBrowser/1.0".into()),
    };
    let out = task
        .execute(&env.db, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(out, Outcome::Completed);
    let seen = fx.seen_ctx.lock().unwrap();
    assert!(seen.len() >= 3, "probe plus several segment requests");
    for line in seen.iter() {
        assert_eq!(
            line, "sid=abc123; theme=dark|https://example.org/page|TestBrowser/1.0",
            "every request must carry the browser context"
        );
    }
}
