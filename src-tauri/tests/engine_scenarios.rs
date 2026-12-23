//! Failure-mode and protocol scenarios for the download engine, driven by a scripted HTTP
//! server so each test can make the server misbehave in exactly one way.

use bystro_desktop::download_engine::{DownloadTask, Outcome};
use bystro_desktop::sqlite_db::{Database, NewDownload};
use bytes::Bytes;
use http_body_util::{combinators::BoxBody, BodyExt, StreamBody};
use hyper::body::Frame;
use hyper::service::service_fn;
use hyper::{Method, Request, Response};
use hyper_util::rt::TokioIo;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

type Body = BoxBody<Bytes, std::io::Error>;

#[derive(Clone, Debug)]
struct Req {
    method: Method,
    path: String,
    range: Option<(usize, usize)>,
    /// 0-based index among GET requests, in arrival order.
    get_no: usize,
}

struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    /// Advertise this Content-Length instead of `body.len()`. `None` with
    /// `chunked` set means no Content-Length at all.
    declared_len: Option<usize>,
    chunked: bool,
    /// Drop the connection after this many body bytes.
    fail_after: Option<usize>,
    chunk_delay_ms: u64,
}

impl Reply {
    fn status(code: u16) -> Self {
        Reply {
            status: code,
            headers: vec![],
            body: vec![],
            declared_len: None,
            chunked: false,
            fail_after: None,
            chunk_delay_ms: 0,
        }
    }
    fn header(mut self, k: &'static str, v: impl Into<String>) -> Self {
        self.headers.push((k, v.into()));
        self
    }
}

type Handler = Arc<dyn Fn(&Req) -> Reply + Send + Sync>;

fn test_data(len: usize, seed: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i.wrapping_mul(31).wrapping_add(seed) ^ (i >> 8)) as u8)
        .collect()
}

fn sha(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

/// A well-behaved range-capable server reply for `data`.
fn standard(data: &[u8], etag: &str, req: &Req) -> Reply {
    let total = data.len();
    let base = |s: u16| {
        Reply::status(s)
            .header("ETag", etag)
            .header("Accept-Ranges", "bytes")
    };
    if req.method == Method::HEAD {
        let mut r = base(200);
        r.declared_len = Some(total);
        return r;
    }
    match req.range {
        Some((a, e)) => {
            let e = e.min(total - 1);
            let mut r = base(206).header("Content-Range", format!("bytes {a}-{e}/{total}"));
            r.body = data[a..=e].to_vec();
            r
        }
        None => {
            let mut r = base(200);
            r.body = data.to_vec();
            r
        }
    }
}

fn parse_range(v: &str) -> Option<(usize, usize)> {
    let (a, e) = v.strip_prefix("bytes=")?.split_once('-')?;
    Some((a.parse().ok()?, e.parse().ok()?))
}

fn body_of(reply: &Reply) -> Body {
    const CHUNK: usize = 64 * 1024;
    let data = Arc::new(reply.body.clone());
    let fail_after = reply.fail_after;
    let delay = reply.chunk_delay_ms;
    let stream = futures_util::stream::unfold(0usize, move |pos| {
        let data = Arc::clone(&data);
        async move {
            if pos >= data.len() {
                return None;
            }
            if let Some(limit) = fail_after {
                if pos >= limit {
                    // let the bytes already queued reach the client before the reset,
                    // otherwise the server drops its write buffer along with the connection
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    return Some((
                        Err(std::io::Error::new(
                            std::io::ErrorKind::ConnectionReset,
                            "scripted disconnect",
                        )),
                        data.len(),
                    ));
                }
            }
            if delay > 0 {
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
            let end = (pos + CHUNK).min(data.len());
            let end = fail_after.map_or(end, |l| end.min(l.max(pos + 1)));
            Some((
                Ok::<_, std::io::Error>(Frame::data(Bytes::copy_from_slice(&data[pos..end]))),
                end,
            ))
        }
    });
    StreamBody::new(stream).boxed()
}

/// Returns the base URL (no trailing slash).
async fn spawn(handler: Handler) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let gets = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let handler = Arc::clone(&handler);
            let gets = Arc::clone(&gets);
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<hyper::body::Incoming>| {
                    let handler = Arc::clone(&handler);
                    let gets = Arc::clone(&gets);
                    async move {
                        let get_no = if req.method() == Method::GET {
                            gets.fetch_add(1, Ordering::SeqCst)
                        } else {
                            0
                        };
                        let info = Req {
                            method: req.method().clone(),
                            path: req.uri().path().to_string(),
                            range: req
                                .headers()
                                .get("range")
                                .and_then(|v| v.to_str().ok())
                                .and_then(parse_range),
                            get_no,
                        };
                        let reply = handler(&info);
                        let mut b = Response::builder().status(reply.status);
                        for (k, v) in &reply.headers {
                            b = b.header(*k, v);
                        }
                        if let Some(n) = reply
                            .declared_len
                            .or_else(|| (!reply.chunked).then_some(reply.body.len()))
                        {
                            b = b.header("Content-Length", n);
                        }
                        let body = if info.method == Method::HEAD {
                            http_body_util::Empty::new()
                                .map_err(|never| match never {})
                                .boxed()
                        } else {
                            body_of(&reply)
                        };
                        Ok::<_, std::convert::Infallible>(b.body(body).unwrap())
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
        let dir = std::env::temp_dir().join(format!("bystro-sc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
        Env { db, dir }
    }
    fn add(&self, id: &str, url: &str) {
        self.db
            .insert_download(&NewDownload {
                id,
                name: "file.bin",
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
    async fn run(&self, id: &str) -> anyhow::Result<Outcome> {
        self.task(id)
            .execute(&self.db, CancellationToken::new())
            .await
    }
    fn final_bytes(&self, id: &str) -> Vec<u8> {
        let row = self.db.get_download(id).unwrap().unwrap();
        std::fs::read(row.final_path.expect("final path")).unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const SIZE: usize = 4 * 1024 * 1024 + 17;

#[tokio::test]
async fn transient_5xx_responses_are_retried_until_success() {
    let data = Arc::new(test_data(SIZE, 1));
    let d = Arc::clone(&data);
    let base = spawn(Arc::new(move |req: &Req| {
        if req.method == Method::GET && req.get_no == 0 {
            return Reply::status(503).header("Retry-After", "0");
        }
        if req.method == Method::GET && req.get_no == 1 {
            return Reply::status(500);
        }
        standard(&d, "\"v1\"", req)
    }))
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));

    assert_eq!(env.run("a").await.unwrap(), Outcome::Completed);
    assert_eq!(sha(&env.final_bytes("a")), sha(&data));
}

#[tokio::test]
async fn mid_stream_disconnect_resumes_from_last_written_byte() {
    let data = Arc::new(test_data(SIZE, 2));
    let starts = Arc::new(Mutex::new(Vec::<usize>::new()));
    let (d, s) = (Arc::clone(&data), Arc::clone(&starts));
    let base = spawn(Arc::new(move |req: &Req| {
        let mut r = standard(&d, "\"v1\"", req);
        if req.method == Method::GET {
            s.lock().unwrap().push(req.range.map_or(0, |r| r.0));
            if req.get_no == 0 {
                // promise the whole segment, deliver 300 KB, then reset the connection
                r.declared_len = Some(r.body.len());
                r.fail_after = Some(300_000);
            }
        }
        r
    }))
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));

    assert_eq!(env.run("a").await.unwrap(), Outcome::Completed);
    assert_eq!(sha(&env.final_bytes("a")), sha(&data));

    let mut distinct = starts.lock().unwrap().clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert!(
        distinct.len() >= 5,
        "4 segment starts plus at least one mid-segment resume offset, got {distinct:?}"
    );
}

#[tokio::test]
async fn range_not_satisfiable_fails_with_a_clear_error() {
    let data = Arc::new(test_data(SIZE, 3));
    let d = Arc::clone(&data);
    let base = spawn(Arc::new(move |req: &Req| {
        if req.method == Method::GET && req.range.is_some_and(|r| r.0 > 0) {
            return Reply::status(416);
        }
        standard(&d, "\"v1\"", req)
    }))
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));

    let err = env.run("a").await.unwrap_err();
    assert!(format!("{err:#}").contains("416"), "got: {err:#}");
}

#[tokio::test]
async fn server_that_ignores_range_on_later_segments_is_reported_not_corrupted() {
    let data = Arc::new(test_data(SIZE, 4));
    let d = Arc::clone(&data);
    let base = spawn(Arc::new(move |req: &Req| {
        if req.method == Method::GET && req.range.is_some_and(|r| r.0 > 0) {
            let mut r = Reply::status(200).header("Accept-Ranges", "bytes");
            r.body = d.to_vec(); // full body instead of the requested slice
            return r;
        }
        standard(&d, "\"v1\"", req)
    }))
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));

    let err = env.run("a").await.unwrap_err();
    assert!(
        format!("{err:#}").contains("the file on the server changed"),
        "got: {err:#}"
    );
    assert!(
        env.db
            .get_download("a")
            .unwrap()
            .unwrap()
            .final_path
            .is_none(),
        "a failed download must not produce a final file"
    );
}

#[tokio::test]
async fn redirects_are_followed_for_probe_and_segments() {
    let data = Arc::new(test_data(SIZE, 5));
    let d = Arc::clone(&data);
    let base = spawn(Arc::new(move |req: &Req| {
        if req.path == "/old" {
            return Reply::status(302).header("Location", "/real/file.bin");
        }
        standard(&d, "\"v1\"", req)
    }))
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/old"));

    assert_eq!(env.run("a").await.unwrap(), Outcome::Completed);
    assert_eq!(sha(&env.final_bytes("a")), sha(&data));
}

#[tokio::test]
async fn unknown_length_chunked_response_downloads_as_a_single_stream() {
    let data = Arc::new(test_data(3 * 1024 * 1024 + 9, 6));
    let d = Arc::clone(&data);
    let base = spawn(Arc::new(move |req: &Req| {
        // no Content-Length, no range support, chunked transfer encoding
        let mut r = Reply::status(200);
        r.chunked = true;
        if req.method == Method::GET {
            r.body = d.to_vec();
        }
        r
    }))
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));

    assert_eq!(env.run("a").await.unwrap(), Outcome::Completed);
    assert_eq!(sha(&env.final_bytes("a")), sha(&data));
    assert_eq!(env.db.get_segments("a").unwrap().len(), 1);
}

#[tokio::test]
async fn changed_etag_on_resume_discards_the_stale_partial_file() {
    let v1 = test_data(SIZE, 7);
    let v2 = test_data(SIZE, 8); // same length, different bytes
    let current = Arc::new(Mutex::new((v1.clone(), "\"v1\"".to_string())));
    let c = Arc::clone(&current);
    let base = spawn(Arc::new(move |req: &Req| {
        let (data, etag) = c.lock().unwrap().clone();
        let mut r = standard(&data, &etag, req);
        r.chunk_delay_ms = 20;
        r
    }))
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));

    let cancel = CancellationToken::new();
    let (db, task, token) = (env.db.clone(), env.task("a"), cancel.clone());
    let first = tokio::spawn(async move { task.execute(&db, token).await });
    let mut waited = 0;
    while env.db.get_download("a").unwrap().unwrap().downloaded_bytes == 0 {
        tokio::time::sleep(Duration::from_millis(20)).await;
        waited += 1;
        assert!(waited < 500, "no progress was ever persisted");
    }
    cancel.cancel();
    assert_eq!(first.await.unwrap().unwrap(), Outcome::Paused);

    *current.lock().unwrap() = (v2.clone(), "\"v2\"".to_string());

    assert_eq!(env.run("a").await.unwrap(), Outcome::Completed);
    assert_eq!(
        sha(&env.final_bytes("a")),
        sha(&v2),
        "must contain only the new version, with no v1 bytes mixed in"
    );
}

fn dir_is_empty(p: &std::path::Path) -> bool {
    std::fs::read_dir(p).map_or(true, |mut d| d.next().is_none())
}

#[tokio::test]
async fn expected_sha256_mismatch_fails_and_keeps_file_out_of_save_dir() {
    let data = Arc::new(test_data(SIZE, 5));
    let d = Arc::clone(&data);
    let base = spawn(Arc::new(move |req: &Req| standard(&d, "\"v1\"", req))).await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));
    env.db
        .set_expected_sha256("a", Some(&"0".repeat(64)))
        .unwrap();

    let err = env.run("a").await.unwrap_err();
    assert!(format!("{err:#}").contains("checksum mismatch"), "{err:#}");
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.status, "failed");
    assert!(row.error.unwrap().contains("checksum mismatch"));
    assert!(row.final_path.is_none());
    assert!(dir_is_empty(&env.dir.join("dl")));
    assert!(!env.dir.join("tmp/a.part").exists());
}

#[tokio::test]
async fn expected_sha256_match_completes() {
    let data = Arc::new(test_data(SIZE, 6));
    let d = Arc::clone(&data);
    let base = spawn(Arc::new(move |req: &Req| standard(&d, "\"v1\"", req))).await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));
    env.db
        .set_expected_sha256("a", Some(&sha(&data).to_uppercase()))
        .unwrap();
    // uppercase input is normalised by callers; the engine accepts either case
    assert_eq!(env.run("a").await.unwrap(), Outcome::Completed);
    assert!(env
        .db
        .get_download("a")
        .unwrap()
        .unwrap()
        .final_path
        .is_some());
}

fn b64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[tokio::test]
async fn digest_header_is_verified_and_a_wrong_one_fails() {
    for (good, label) in [(true, "good"), (false, "bad")] {
        let data = Arc::new(test_data(SIZE, 7));
        let d = Arc::clone(&data);
        let digest = if good {
            b64(&Sha256::digest(&*data))
        } else {
            b64(&[9u8; 32])
        };
        let base = spawn(Arc::new(move |req: &Req| {
            standard(&d, "\"v1\"", req).header("Digest", format!("sha-256={digest}"))
        }))
        .await;
        let env = Env::new();
        env.add("a", &format!("{base}/file.bin"));
        let res = env.run("a").await;
        if good {
            assert_eq!(res.unwrap(), Outcome::Completed, "{label}");
        } else {
            assert!(format!("{:#}", res.unwrap_err()).contains("checksum mismatch"));
            assert!(dir_is_empty(&env.dir.join("dl")));
        }
    }
}

#[tokio::test]
async fn content_md5_header_is_verified() {
    let data = Arc::new(test_data(SIZE, 8));
    let d = Arc::clone(&data);
    let md5 = b64(&md5::compute(&*data).0);
    let base = spawn(Arc::new(move |req: &Req| {
        standard(&d, "\"v1\"", req).header("Content-MD5", md5.clone())
    }))
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));
    assert_eq!(env.run("a").await.unwrap(), Outcome::Completed);

    let d = Arc::clone(&data);
    let base = spawn(Arc::new(move |req: &Req| {
        standard(&d, "\"v1\"", req).header("Content-MD5", b64(&[1u8; 16]))
    }))
    .await;
    env.add("b", &format!("{base}/file.bin"));
    let err = env.run("b").await.unwrap_err();
    assert!(format!("{err:#}").contains("checksum mismatch"), "{err:#}");
}

#[tokio::test]
async fn changed_file_discards_part_and_segments_and_a_retry_restarts_cleanly() {
    let data = Arc::new(test_data(SIZE, 9));
    let changed = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (d, c) = (Arc::clone(&data), Arc::clone(&changed));
    let base = spawn(Arc::new(move |req: &Req| {
        if c.load(Ordering::SeqCst)
            && req.method == Method::GET
            && req.range.is_some_and(|r| r.0 > 0)
        {
            let mut r = Reply::status(200);
            r.body = d.to_vec();
            return r;
        }
        standard(&d, "\"v1\"", req)
    }))
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));

    let err = env.run("a").await.unwrap_err();
    assert!(format!("{err:#}").contains("the file on the server changed"));
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.status, "failed");
    assert!(row
        .error
        .unwrap()
        .contains("the file on the server changed"));
    assert!(!env.dir.join("tmp/a.part").exists());
    assert!(env.db.get_segments("a").unwrap().is_empty());
    assert_eq!(row.downloaded_bytes, 0);

    changed.store(false, Ordering::SeqCst);
    assert_eq!(env.run("a").await.unwrap(), Outcome::Completed);
    assert_eq!(sha(&env.final_bytes("a")), sha(&data));
}

#[tokio::test]
async fn precondition_failed_is_reported_as_changed_file() {
    let data = Arc::new(test_data(SIZE, 10));
    let d = Arc::clone(&data);
    let base = spawn(Arc::new(move |req: &Req| {
        if req.method == Method::GET && req.range.is_some_and(|r| r.0 > 0) {
            return Reply::status(412);
        }
        standard(&d, "\"v1\"", req)
    }))
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));
    let err = env.run("a").await.unwrap_err();
    assert!(format!("{err:#}").contains("the file on the server changed"));
    assert!(!env.dir.join("tmp/a.part").exists());
}

#[tokio::test]
async fn wrong_content_range_is_rejected() {
    let data = Arc::new(test_data(SIZE, 11));
    let d = Arc::clone(&data);
    let base = spawn(Arc::new(move |req: &Req| {
        if req.method == Method::GET && req.range.is_some_and(|r| r.0 > 0) {
            // body and header describe a different slice than the one requested
            let mut r = Reply::status(206)
                .header("Accept-Ranges", "bytes")
                .header("Content-Range", format!("bytes 0-9/{}", d.len()));
            r.body = d[..10].to_vec();
            return r;
        }
        standard(&d, "\"v1\"", req)
    }))
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));
    let err = env.run("a").await.unwrap_err();
    assert!(
        format!("{err:#}").contains("unexpected Content-Range"),
        "{err:#}"
    );
    assert!(env
        .db
        .get_download("a")
        .unwrap()
        .unwrap()
        .final_path
        .is_none());
}

#[tokio::test]
async fn short_body_is_retried_from_the_last_written_byte() {
    let data = Arc::new(test_data(SIZE, 12));
    let d = Arc::clone(&data);
    let base = spawn(Arc::new(move |req: &Req| {
        // the first ranged GET delivers only part of its slice, with a clean end of body
        if req.method == Method::GET && req.get_no == 0 {
            if let Some((a, e)) = req.range {
                let e = e.min(d.len() - 1);
                let cut = a + (e - a) / 2;
                let mut r = Reply::status(206)
                    .header("ETag", "\"v1\"")
                    .header("Accept-Ranges", "bytes")
                    .header("Content-Range", format!("bytes {a}-{cut}/{}", d.len()));
                r.body = d[a..=cut].to_vec();
                return r;
            }
        }
        standard(&d, "\"v1\"", req)
    }))
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/file.bin"));
    assert_eq!(env.run("a").await.unwrap(), Outcome::Completed);
    assert_eq!(sha(&env.final_bytes("a")), sha(&data));
}
