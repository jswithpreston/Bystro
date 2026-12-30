//! Manager-level lifecycle tests: crash recovery and deleting a running download.

use bystro_desktop::download_manager::DownloadManager;
use bystro_desktop::sqlite_db::{Database, NewDownload};
use bytes::Bytes;
use http_body_util::{combinators::BoxBody, BodyExt, StreamBody};
use hyper::body::Frame;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use std::convert::Infallible;
use std::path::PathBuf;
use std::time::Duration;

struct Env {
    db: Database,
    dir: PathBuf,
}

impl Env {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("bystro-ml-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
        Env { db, dir }
    }
    fn add(&self, id: &str, url: &str) {
        self.db
            .insert_download(&NewDownload {
                id,
                name: "f.bin",
                url,
                total_size: 0,
                category: "other",
                priority: "normal",
                connections_count: 1,
            })
            .unwrap();
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn recover_interrupted_pauses_only_inflight_downloads() {
    let env = Env::new();
    for id in ["q", "d", "c", "f", "p"] {
        env.add(id, "http://127.0.0.1:9/x");
    }
    env.db.update_status("d", "downloading").unwrap();
    env.db.set_completed("c", "/x", "h").unwrap();
    env.db.set_failed("f", "boom").unwrap();
    env.db.update_status("p", "paused").unwrap();

    let m = DownloadManager::new(env.db.clone(), env.dir.join("tmp"), env.dir.join("dl"));
    m.recover_interrupted();
    let st = |id: &str| env.db.get_download(id).unwrap().unwrap().status;
    assert_eq!(st("q"), "paused");
    assert_eq!(st("d"), "paused");
    assert_eq!(st("c"), "completed");
    assert_eq!(st("f"), "failed");
    assert_eq!(st("p"), "paused");
}

/// Slow endless-ish body without range support: one stream that keeps the task running.
async fn slow_server() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/f.bin", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            tokio::spawn(async move {
                let svc = service_fn(|_req: Request<hyper::body::Incoming>| async {
                    let stream = futures_util::stream::unfold(0u32, |n| async move {
                        if n >= 200 {
                            return None;
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        Some((
                            Ok::<_, Infallible>(Frame::data(Bytes::from(vec![7u8; 1024]))),
                            n + 1,
                        ))
                    });
                    let body: BoxBody<Bytes, Infallible> = StreamBody::new(stream).boxed();
                    Ok::<_, Infallible>(
                        Response::builder()
                            .header("Content-Length", 200 * 1024)
                            .body(body)
                            .unwrap(),
                    )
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
async fn delete_while_running_removes_row_and_part_file() {
    let url = slow_server().await;
    let env = Env::new();
    env.add("a", &url);
    let m = DownloadManager::new(env.db.clone(), env.dir.join("tmp"), env.dir.join("dl"));
    m.start("a").unwrap();
    let part = env.dir.join("tmp/a.part");
    for _ in 0..100 {
        if part.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(part.exists(), "download should have started writing");
    tokio::time::sleep(Duration::from_millis(200)).await;

    m.delete("a").await.unwrap();
    for _ in 0..100 {
        if !m.is_running("a") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!m.is_running("a"), "cancelled task should stop");
    assert!(env.db.get_download("a").unwrap().is_none());
    assert!(!part.exists());
    assert!(std::fs::read_dir(env.dir.join("dl")).map_or(true, |mut d| d.next().is_none()));
}

#[tokio::test]
async fn delete_returns_only_after_the_task_stopped_and_part_is_gone() {
    let url = slow_server().await;
    let env = Env::new();
    env.add("a", &url);
    let m = DownloadManager::new(env.db.clone(), env.dir.join("tmp"), env.dir.join("dl"));
    m.start("a").unwrap();
    let part = env.dir.join("tmp/a.part");
    for _ in 0..100 {
        if part.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(part.exists());
    m.delete("a").await.unwrap();
    // No polling: the engine task must already be finished and the file removed.
    assert!(!m.is_running("a"));
    assert!(!part.exists());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !part.exists(),
        "a late write must not resurrect the part file"
    );
}

/// Make every UPDATE on `downloads` fail, via a second connection to the same database file.
fn break_status_updates(env: &Env) {
    let conn = rusqlite::Connection::open(env.dir.join("t.db")).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER no_updates BEFORE UPDATE ON downloads
         BEGIN SELECT RAISE(ABORT, 'updates disabled'); END;",
    )
    .unwrap();
}

#[tokio::test]
async fn start_failure_leaves_no_running_entry() {
    let url = slow_server().await;
    let env = Env::new();
    env.add("a", &url);
    let m = DownloadManager::new(env.db.clone(), env.dir.join("tmp"), env.dir.join("dl"));
    break_status_updates(&env);
    assert!(m.start("a").is_err());
    assert!(!m.is_running("a"));
    // The scheduler path must not register a task either when the row cannot be marked.
    m.schedule();
    assert!(!m.is_running("a"));
    assert!(!env.dir.join("tmp/a.part").exists());
}

// ---- the confirmation dialog: Start keeps the download, Cancel removes everything ---------

#[test]
fn confirmation_requests_are_tracked_announced_once_and_cleared() {
    let env = Env::new();
    let m = DownloadManager::new(env.db.clone(), env.dir.join("tmp"), env.dir.join("dl"));
    assert!(!m.is_awaiting_confirmation("a"));
    assert!(!m.take_fresh_confirmations());

    m.request_confirmation("a");
    m.request_confirmation("a"); // a repeat is not a second request
    assert!(m.is_awaiting_confirmation("a"));
    assert!(
        m.take_fresh_confirmations(),
        "the window is raised for a new request"
    );
    assert!(!m.take_fresh_confirmations(), "...but only once");
    assert!(
        m.is_awaiting_confirmation("a"),
        "still waiting for the answer"
    );

    m.confirm("a");
    assert!(!m.is_awaiting_confirmation("a"));
}

#[tokio::test]
async fn cancel_while_downloading_removes_the_row_and_the_partial_file() {
    let url = slow_server().await;
    let env = Env::new();
    env.add("a", &url);
    let m = DownloadManager::new(env.db.clone(), env.dir.join("tmp"), env.dir.join("dl"));
    m.start("a").unwrap();
    m.request_confirmation("a");
    let part = env.dir.join("tmp/a.part");
    for _ in 0..100 {
        if part.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        part.exists(),
        "it is already downloading before anyone clicks Start"
    );

    m.discard("a").await.unwrap();
    assert!(!m.is_awaiting_confirmation("a"));
    assert!(env.db.get_download("a").unwrap().is_none());
    assert!(!part.exists());
    assert!(std::fs::read_dir(env.dir.join("dl")).map_or(true, |mut d| d.next().is_none()));
}

async fn small_server(body: &'static [u8]) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/done.bin", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            tokio::spawn(async move {
                let svc = service_fn(move |_req: Request<hyper::body::Incoming>| async move {
                    Ok::<_, Infallible>(
                        Response::builder()
                            .header("Content-Length", body.len())
                            .body(http_body_util::Full::new(Bytes::from_static(body)))
                            .unwrap(),
                    )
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
async fn cancel_after_the_download_already_finished_deletes_the_finished_file_too() {
    let url = small_server(b"hello from the fixture").await;
    let env = Env::new();
    env.add("a", &url);
    let m = DownloadManager::new(env.db.clone(), env.dir.join("tmp"), env.dir.join("dl"));
    m.start("a").unwrap();
    m.request_confirmation("a");
    for _ in 0..200 {
        if env.db.get_download("a").unwrap().unwrap().status == "completed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(
        row.status, "completed",
        "a small file finishes before the user answers"
    );
    let file = PathBuf::from(row.final_path.unwrap());
    assert!(file.exists());

    m.discard("a").await.unwrap();
    assert!(!file.exists(), "Cancel removes the finished file as well");
    assert!(env.db.get_download("a").unwrap().is_none());
}
