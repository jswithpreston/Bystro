//! The extension daemon over a real socket: every auth/transport rule, plus the happy path
//! all the way to a finished file on disk.

use bystro_desktop::download_manager::DownloadManager;
use bystro_desktop::rpc_daemon::{self, DaemonStatus, RpcContext};
use bystro_desktop::sqlite_db::Database;
use bytes::Bytes;
use http_body_util::Full;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef";

struct Daemon {
    port: u16,
    db: Database,
    dir: PathBuf,
    client: reqwest::Client,
}

impl Daemon {
    async fn start() -> Self {
        let dir = std::env::temp_dir().join(format!("bystro-dh-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
        let manager = DownloadManager::new(db.clone(), dir.join("tmp"), dir.join("dl"));
        let listener = rpc_daemon::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let ctx = RpcContext {
            db: db.clone(),
            manager,
            token: Arc::new(TOKEN.to_string()),
            port,
            status: Arc::new(DaemonStatus::default()),
        };
        tokio::spawn(rpc_daemon::serve(listener, ctx));
        Daemon {
            port,
            db,
            dir,
            client: reqwest::Client::new(),
        }
    }

    fn post(&self) -> reqwest::RequestBuilder {
        self.client
            .post(format!("http://127.0.0.1:{}/", self.port))
            .header("Authorization", format!("Bearer {TOKEN}"))
            .header("Content-Type", "application/json")
    }

    async fn rpc(&self, method: &str, params: Value) -> Value {
        self.post()
            .json(&json!({"jsonrpc": "2.0", "method": method, "params": params, "id": 1}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Serves `data` at any path, with range support.
async fn file_server(data: Vec<u8>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/get?id=7", listener.local_addr().unwrap());
    let data = Arc::new(data);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let data = Arc::clone(&data);
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<hyper::body::Incoming>| {
                    let data = Arc::clone(&data);
                    async move {
                        let total = data.len();
                        let b = Response::builder()
                            .header("Accept-Ranges", "bytes")
                            .header("ETag", "\"x\"")
                            .header(
                                "Content-Disposition",
                                "attachment; filename=\"server name.bin\"",
                            );
                        let range = req
                            .headers()
                            .get("range")
                            .and_then(|v| v.to_str().ok())
                            .and_then(|v| v.strip_prefix("bytes="))
                            .and_then(|v| v.split_once('-'))
                            .and_then(|(a, e)| {
                                Some((a.parse::<usize>().ok()?, e.parse::<usize>().ok()?))
                            });
                        let resp = if req.method() == hyper::Method::HEAD {
                            b.header("Content-Length", total)
                                .body(Full::new(Bytes::new()))
                        } else if let Some((a, e)) = range {
                            let e = e.min(total - 1);
                            b.status(206)
                                .header("Content-Range", format!("bytes {a}-{e}/{total}"))
                                .body(Full::new(Bytes::copy_from_slice(&data[a..=e])))
                        } else {
                            b.body(Full::new(Bytes::copy_from_slice(&data)))
                        };
                        Ok::<_, std::convert::Infallible>(resp.unwrap())
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), svc)
                    .await;
            });
        }
    });
    url
}

#[tokio::test]
async fn rejects_missing_and_wrong_tokens() {
    let d = Daemon::start().await;
    let url = format!("http://127.0.0.1:{}/", d.port);
    let body = json!({"jsonrpc":"2.0","method":"ping","id":1});

    let r = d
        .client
        .post(&url)
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);

    let r = d
        .client
        .post(&url)
        .header("Authorization", "Bearer wrong")
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
}

#[tokio::test]
async fn rejects_foreign_origin_bad_host_wrong_content_type_and_get() {
    let d = Daemon::start().await;
    let ping = json!({"jsonrpc":"2.0","method":"ping","id":1});

    let r = d
        .post()
        .header("Origin", "https://evil.example")
        .json(&ping)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403, "a normal web origin must be refused");

    let r = d
        .post()
        .header("Host", "evil.example")
        .json(&ping)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403, "DNS-rebinding Host must be refused");

    let r = d
        .client
        .post(format!("http://127.0.0.1:{}/", d.port))
        .header("Authorization", format!("Bearer {TOKEN}"))
        .header("Content-Type", "text/plain")
        .body(ping.to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 415);

    let r = d
        .client
        .get(format!("http://127.0.0.1:{}/", d.port))
        .header("Authorization", format!("Bearer {TOKEN}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 405);
}

#[tokio::test]
async fn extension_origin_is_accepted_and_echoed_for_cors() {
    let d = Daemon::start().await;
    let r = d
        .post()
        .header("Origin", "chrome-extension://abcdef")
        .json(&json!({"jsonrpc":"2.0","method":"ping","id":1}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(
        r.headers()["access-control-allow-origin"],
        "chrome-extension://abcdef"
    );
}

#[tokio::test]
async fn oversized_and_malformed_bodies_are_rejected() {
    let d = Daemon::start().await;

    let r = d
        .post()
        .body(format!(
            r#"{{"method":"ping","pad":"{}"}}"#,
            "x".repeat(200_000)
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 413);

    let v: Value = d
        .post()
        .body("{not json")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["error"]["code"], -32700);

    let v = d.rpc("no_such_method", json!({})).await;
    assert_eq!(v["error"]["code"], -32601);
    assert_eq!(d.rpc("ping", json!({})).await["result"], "pong");
}

#[tokio::test]
async fn invalid_downloads_are_rejected_and_never_queued() {
    let d = Daemon::start().await;
    for url in [
        "file:///etc/passwd",
        "gopher://example.com/x",
        "javascript:alert(1)",
        "not a url",
    ] {
        let v = d.rpc("catch_download", json!({ "url": url })).await;
        assert_eq!(v["error"]["code"], -32602, "{url}");
    }
    assert!(d.db.get_all_downloads().unwrap().is_empty());
}

#[tokio::test]
async fn valid_catch_download_runs_to_a_finished_file() {
    let data: Vec<u8> = (0..2_500_000usize).map(|i| (i * 7 % 251) as u8).collect();
    let url = file_server(data.clone()).await;
    let d = Daemon::start().await;

    let v = d
        .rpc(
            "catch_download",
            json!({
                "url": url,
                // a hostile name must be reduced to a plain file name
                "filename": "../../etc/evil.bin",
                "referrer": "https://example.org/",
                "cookies": "sid=1",
                "user_agent": "UA",
                "size": 5
            }),
        )
        .await;
    assert_eq!(v["result"]["status"], "started", "{v}");
    let id = v["result"]["download_id"].as_str().unwrap().to_string();

    let mut row = d.db.get_download(&id).unwrap().unwrap();
    for _ in 0..200 {
        if row.status == "completed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        row = d.db.get_download(&id).unwrap().unwrap();
    }
    assert_eq!(row.status, "completed", "error: {:?}", row.error);
    let path = PathBuf::from(row.final_path.unwrap());
    assert_eq!(
        path.parent().unwrap(),
        d.dir.join("dl"),
        "stays inside the save dir"
    );
    assert_eq!(path.file_name().unwrap(), "evil.bin");
    assert_eq!(std::fs::read(path).unwrap(), data);
    assert_eq!(
        row.total_size,
        data.len() as u64,
        "client-supplied size is ignored"
    );
}

#[tokio::test]
async fn unnamed_download_is_named_from_the_server_not_the_url() {
    let data: Vec<u8> = (0..1_200_000usize).map(|i| (i % 253) as u8).collect();
    let url = file_server(data.clone()).await;
    let d = Daemon::start().await;

    // no "filename": the extension often does not know it yet
    let v = d.rpc("catch_download", json!({ "url": url })).await;
    let id = v["result"]["download_id"].as_str().unwrap().to_string();

    let mut row = d.db.get_download(&id).unwrap().unwrap();
    for _ in 0..200 {
        if row.status == "completed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        row = d.db.get_download(&id).unwrap().unwrap();
    }
    assert_eq!(row.status, "completed", "error: {:?}", row.error);
    assert_eq!(row.name, "server name.bin");
    let path = PathBuf::from(row.final_path.unwrap());
    assert_eq!(path.file_name().unwrap(), "server name.bin");
    assert_eq!(std::fs::read(path).unwrap(), data);
}

#[tokio::test]
async fn expected_sha256_is_enforced_and_validated() {
    let data: Vec<u8> = (0..1_200_000usize).map(|i| (i % 251) as u8).collect();
    let url = file_server(data).await;
    let d = Daemon::start().await;

    let bad_format = d
        .rpc("catch_download", json!({ "url": url, "sha256": "nothex" }))
        .await;
    assert_eq!(bad_format["error"]["code"], -32602);

    let wrong = "0".repeat(64);
    let v = d
        .rpc("catch_download", json!({ "url": url, "sha256": wrong }))
        .await;
    let id = v["result"]["download_id"].as_str().unwrap().to_string();
    let mut row = d.db.get_download(&id).unwrap().unwrap();
    for _ in 0..200 {
        if row.status == "failed" || row.status == "completed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        row = d.db.get_download(&id).unwrap().unwrap();
    }
    assert_eq!(row.status, "failed");
    assert!(row.error.unwrap().contains("checksum mismatch"));
}

#[tokio::test]
async fn magnet_and_ftp_links_are_accepted_and_stored_with_their_kind() {
    let d = Daemon::start().await;
    let magnet = "magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a&dn=Some+Linux+ISO";
    let v = d.rpc("catch_download", json!({ "url": magnet })).await;
    let id = v["result"]["download_id"].as_str().unwrap().to_string();
    let row = d.db.get_download(&id).unwrap().unwrap();
    assert_eq!(row.kind, "magnet");
    assert_eq!(row.name, "Some Linux ISO");

    let v = d
        .rpc(
            "catch_download",
            json!({ "url": "ftp://ftp.example.test/pub/a.iso" }),
        )
        .await;
    let id = v["result"]["download_id"].as_str().unwrap().to_string();
    let row = d.db.get_download(&id).unwrap().unwrap();
    assert_eq!(row.kind, "ftp");
    assert_eq!(row.name, "a.iso");

    for bad in ["file:///etc/passwd", "magnet:?dn=nohash", "gopher://x/y"] {
        let v = d.rpc("catch_download", json!({ "url": bad })).await;
        assert_eq!(v["error"]["code"], -32602, "{bad}");
    }
}

#[tokio::test]
async fn catch_download_echoes_the_confirm_flag() {
    let url = file_server(vec![7u8; 4096]).await;
    let d = Daemon::start().await;

    let v = d
        .rpc("catch_download", json!({"url": url, "confirm": true}))
        .await;
    assert_eq!(v["result"]["status"], "started", "{v}");
    assert_eq!(v["result"]["confirm"], true, "{v}");
    assert_eq!(v["result"]["confirm_mode"], "app", "{v}");

    let v = d.rpc("catch_download", json!({"url": url})).await;
    assert_eq!(v["result"]["status"], "started", "{v}");
    assert_eq!(v["result"]["confirm"], false, "{v}");
    assert_eq!(v["result"]["confirm_mode"], "none", "{v}");
}

#[tokio::test]
async fn browser_confirm_status_and_discard() {
    let url = file_server(vec![7u8; 4096]).await;
    let d = Daemon::start().await;

    let v = d
        .rpc("catch_download", json!({"url": url, "confirm": "browser"}))
        .await;
    assert_eq!(v["result"]["confirm"], true, "{v}");
    assert_eq!(v["result"]["confirm_mode"], "browser", "{v}");
    let id = v["result"]["download_id"].as_str().unwrap().to_string();

    let s = d.rpc("download_status", json!({"id": id})).await;
    assert_eq!(s["result"]["id"], id.as_str(), "{s}");
    assert!(s["result"]["save_dir"].as_str().is_some(), "{s}");
    assert!(s["result"]["total_size"].is_number(), "{s}");
    let s = d.rpc("download_status", json!({"id": "nope"})).await;
    assert_eq!(s["error"]["code"], -32004, "{s}");

    let v = d.rpc("discard_download", json!({"id": id})).await;
    assert_eq!(v["result"]["ok"], true, "{v}");
    let mut gone = false;
    for _ in 0..100 {
        if d.db.get_download(&id).unwrap().is_none() {
            gone = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(gone, "row was not deleted");

    let v = d.rpc("discard_download", json!({"id": id})).await;
    assert_eq!(v["error"]["code"], -32004, "{v}");
}

#[tokio::test]
async fn confirm_download_clears_pending_state() {
    let url = file_server(vec![7u8; 4096]).await;
    let d = Daemon::start().await;
    let v = d
        .rpc("catch_download", json!({"url": url, "confirm": "browser"}))
        .await;
    let id = v["result"]["download_id"].as_str().unwrap().to_string();
    let v = d.rpc("confirm_download", json!({"id": id})).await;
    assert_eq!(v["result"]["ok"], true, "{v}");
    let v = d.rpc("confirm_download", json!({"id": "unknown"})).await;
    assert_eq!(v["result"]["ok"], true, "{v}");
    let v = d.rpc("discard_download", json!({"id": id})).await;
    assert_eq!(v["error"]["code"], -32004, "{v}");
    assert!(d.db.get_download(&id).unwrap().is_some());
}
