//! Tests that run the REAL yt-dlp, ffmpeg (and megatools) installed on the machine.
//!
//! Each test skips (prints SKIP and passes) when a tool is missing, so a plain `cargo test` on
//! a machine without them stays green. CI's `tools-e2e` job installs the tools and sets
//! `BYSTRO_REQUIRE_TOOLS=1`, which turns a missing tool into a failure.
//!
//! Everything is local: ffmpeg generates a tiny HLS stream, a local HTTP server serves it.
//! Real Mega and real video sites are never contacted.

use bystro_desktop::download_manager::DownloadManager;
use bystro_desktop::sqlite_db::{Database, NewDownload};
use bytes::Bytes;
use http_body_util::Full;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn have(tool: &str) -> bool {
    Command::new(tool)
        .arg("-version")
        .output()
        .map(|o| o.status.success() || !o.stdout.is_empty() || !o.stderr.is_empty())
        .unwrap_or(false)
}

/// True when the test should run. Missing tools skip, unless CI demands them.
fn tools_ready(tools: &[&str]) -> bool {
    let missing: Vec<&&str> = tools.iter().filter(|t| !have(t)).collect();
    if missing.is_empty() {
        return true;
    }
    if std::env::var_os("BYSTRO_REQUIRE_TOOLS").is_some() {
        panic!("BYSTRO_REQUIRE_TOOLS is set but {missing:?} is not installed");
    }
    eprintln!("SKIP: {missing:?} not installed");
    false
}

/// Generate a 4 second HLS stream (2 s segments) with ffmpeg into `dir`.
fn make_hls(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let out = Command::new("ffmpeg")
        .current_dir(dir)
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=4:size=160x120:rate=10",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=4",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-f",
            "hls",
            "-hls_time",
            "2",
            "-hls_playlist_type",
            "vod",
            "-hls_segment_filename",
            "seg%d.ts",
            "index.m3u8",
        ])
        .output()
        .expect("run ffmpeg");
    assert!(
        out.status.success(),
        "ffmpeg: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Serve `root` over HTTP; `/page` is a web page embedding the HLS stream.
async fn serve(root: PathBuf) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let root = Arc::new(root);
    let page = Arc::new(format!(
        "<html><head><title>Local HLS page</title></head><body><video controls><source src=\"{base}/index.m3u8\" type=\"application/x-mpegURL\"></video></body></html>"
    ));
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let (root, page) = (Arc::clone(&root), Arc::clone(&page));
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<hyper::body::Incoming>| {
                    let (root, page) = (Arc::clone(&root), Arc::clone(&page));
                    async move {
                        let path = req.uri().path().trim_start_matches('/').to_string();
                        let resp = if path == "page" {
                            Response::builder()
                                .header("Content-Type", "text/html; charset=utf-8")
                                .body(Full::new(Bytes::from(page.as_bytes().to_vec())))
                        } else if path.contains('/') || path.contains("..") {
                            Response::builder()
                                .status(404)
                                .body(Full::new(Bytes::new()))
                        } else {
                            match std::fs::read(root.join(&path)) {
                                Ok(b) => {
                                    let ct = if path.ends_with(".m3u8") {
                                        "application/vnd.apple.mpegurl"
                                    } else {
                                        "video/mp2t"
                                    };
                                    Response::builder()
                                        .header("Content-Type", ct)
                                        .body(Full::new(Bytes::from(b)))
                                }
                                Err(_) => Response::builder()
                                    .status(404)
                                    .body(Full::new(Bytes::new())),
                            }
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
    base
}

struct Env {
    db: Database,
    dir: PathBuf,
    manager: DownloadManager,
}

impl Env {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("bystro-tools-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
        let manager = DownloadManager::new(db.clone(), dir.join("tmp"), dir.join("dl"));
        Env { db, dir, manager }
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
                connections_count: 2,
            })
            .unwrap();
    }
    async fn finish(&self, id: &str) -> bystro_desktop::sqlite_db::DbDownloadItem {
        for _ in 0..1200 {
            let r = self.db.get_download(id).unwrap().unwrap();
            if r.status == "completed" || r.status == "failed" {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("timed out: {:?}", self.db.get_download(id).unwrap());
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn assert_playable_mp4(path: &Path) {
    assert_eq!(
        path.extension().and_then(|e| e.to_str()),
        Some("mp4"),
        "{path:?}"
    );
    assert!(path.metadata().unwrap().len() > 1000);
    if have("ffprobe") {
        let out = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration:stream=codec_type",
                "-of",
                "default=nw=1",
            ])
            .arg(path)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "ffprobe: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains("codec_type=video") && text.contains("codec_type=audio"),
            "{text}"
        );
        let dur: f64 = text
            .lines()
            .find_map(|l| l.strip_prefix("duration="))
            .unwrap()
            .parse()
            .unwrap();
        assert!((3.0..6.0).contains(&dur), "duration {dur}");
    }
}

#[tokio::test]
async fn real_hls_manifest_url_becomes_an_mp4() {
    if !tools_ready(&["yt-dlp", "ffmpeg"]) {
        return;
    }
    let _g = ENV_LOCK.lock().await;
    std::env::remove_var("BYSTRO_YTDLP");
    let env = Env::new();
    make_hls(&env.dir.join("site"));
    let base = serve(env.dir.join("site")).await;

    // The Add Download lookup recognises the stream and reports it without a size.
    let meta = bystro_desktop::meta::fetch_meta(&format!("{base}/index.m3u8"))
        .await
        .unwrap();
    assert_eq!(meta.name, "index.mp4");
    assert_eq!(meta.size, 0);
    assert!(meta.via_resolver);

    env.add("a", &format!("{base}/index.m3u8"));
    env.manager.start("a").unwrap();
    let row = env.finish("a").await;
    assert_eq!(row.status, "completed", "{:?}", row.error);
    assert_eq!(row.kind, "external");
    let path = PathBuf::from(row.final_path.unwrap());
    assert_eq!(path.parent().unwrap(), env.dir.join("dl"));
    assert_playable_mp4(&path);
    assert!(row.total_size > 0 && row.downloaded_bytes == row.total_size);
    assert!(
        !env.dir.join("tmp").join("a").exists(),
        "work folder removed"
    );
}

#[tokio::test]
async fn real_page_that_only_offers_hls_is_downloaded_by_ytdlp() {
    if !tools_ready(&["yt-dlp", "ffmpeg"]) {
        return;
    }
    let _g = ENV_LOCK.lock().await;
    std::env::remove_var("BYSTRO_YTDLP");
    let env = Env::new();
    make_hls(&env.dir.join("site"));
    let base = serve(env.dir.join("site")).await;

    let meta = bystro_desktop::meta::fetch_meta(&format!("{base}/page"))
        .await
        .unwrap();
    assert!(meta.via_resolver, "{meta:?}");
    assert_eq!(meta.size, 0);
    assert!(meta.name.ends_with(".mp4"));

    env.add("p", &format!("{base}/page"));
    env.manager.start("p").unwrap();
    let row = env.finish("p").await;
    assert_eq!(row.status, "completed", "{:?}", row.error);
    assert_eq!(row.kind, "external");
    assert_playable_mp4(&PathBuf::from(row.final_path.unwrap()));
}

#[tokio::test]
async fn real_megatools_rejects_a_malformed_link_without_hanging() {
    if !tools_ready(&["megatools"]) {
        return;
    }
    let _g = ENV_LOCK.lock().await;
    std::env::remove_var("BYSTRO_MEGATOOLS");
    let env = Env::new();
    // No key in the link: megatools refuses it locally, so no network is needed.
    env.add("m", "https://mega.nz/file/AAAAAAAA");
    env.db
        .set_kind("m", bystro_desktop::kind::Kind::External)
        .unwrap();
    env.manager.start("m").unwrap();
    let row = tokio::time::timeout(Duration::from_secs(90), env.finish("m"))
        .await
        .unwrap();
    assert_eq!(row.status, "failed");
    let msg = row.error.unwrap();
    // Depending on the megatools version a bad link either exits non-zero or exits cleanly with
    // nothing downloaded. Both must end as a failed row with a megatools-specific message.
    assert!(
        msg.starts_with("megatools failed")
            || msg.starts_with("megatools finished but produced no file"),
        "{msg}"
    );
    assert!(
        !env.dir.join("dl").exists()
            || std::fs::read_dir(env.dir.join("dl"))
                .unwrap()
                .next()
                .is_none()
    );
}
