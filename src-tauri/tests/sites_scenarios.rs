//! File-sharing link scenarios (Google Drive, Dropbox, OneDrive, MediaFire).
//!
//! The "sites" are a scripted local server serving HAND-WRITTEN approximations of the real
//! pages (tests/fixtures/sites/). The real sites were not reachable when this was written, so
//! these tests prove Bystro's logic, NOT that today's real pages still look like this.
//! `BYSTRO_SITES_TEST_HOSTS` makes the local server play the site.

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
    #[allow(dead_code)]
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
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn dir_is_empty(p: &Path) -> bool {
    std::fs::read_dir(p).map_or(true, |mut d| d.next().is_none())
}

const SIZE: usize = 300 * 1024 + 7;

fn fixture(name: &str, base: &str) -> Vec<u8> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/sites")
        .join(name);
    std::fs::read_to_string(p)
        .unwrap()
        .replace("{BASE}", base)
        .into_bytes()
}

fn page(body: Vec<u8>) -> Reply {
    Reply {
        status: 200,
        headers: vec![("Content-Type", "text/html; charset=utf-8".into())],
        body,
    }
}

fn redirect(to: &str) -> Reply {
    Reply {
        status: 302,
        headers: vec![("Location", to.to_string())],
        body: vec![],
    }
}

fn file(d: &[u8], req: &Req, disposition: Option<&str>) -> Reply {
    let mut r = media(d, req);
    r.headers.retain(|(k, _)| *k != "Content-Type");
    r.headers
        .push(("Content-Type", "application/octet-stream".into()));
    if let Some(n) = disposition {
        r.headers.push((
            "Content-Disposition",
            format!("attachment; filename=\"{n}\""),
        ));
    }
    r
}

/// Start a server and make it play `site` (drive|dropbox|onedrive|mediafire).
async fn site_server(site: &str, make: impl Fn(&str) -> Handler) -> String {
    // The handler needs its own address (for the fixtures), so bind first.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let base = format!("http://{addr}");
    let handler = make(&base);
    let real = spawn_at(addr, handler).await;
    assert_eq!(real, base);
    std::env::set_var("BYSTRO_SITES_TEST_HOSTS", format!("{addr}={site}"));
    base
}

async fn spawn_at(addr: std::net::SocketAddr, handler: Handler) -> String {
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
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
                            path: req
                                .uri()
                                .path_and_query()
                                .map(|p| p.as_str().to_string())
                                .unwrap_or_default(),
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

async fn download(env: &Env, id: &str, url: &str) -> anyhow::Result<Outcome> {
    env.add(id, url);
    env.run(id).await
}

#[tokio::test]
async fn drive_virus_scan_interstitial_is_followed() {
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let seen: Arc<Mutex<Vec<Req>>> = Default::default();
    let s2 = Arc::clone(&seen);
    let d2 = Arc::clone(&d);
    let base = site_server("drive", move |base| {
        let base = base.to_string();
        let (seen, d) = (Arc::clone(&s2), Arc::clone(&d2));
        Arc::new(move |req: &Req| {
            seen.lock().unwrap().push(req.clone());
            if req.path.starts_with("/uc?") {
                page(fixture("drive_virus_scan_warning.html", &base))
            } else if req.path.starts_with("/download?")
                && req.path.contains("confirm=t")
                && req.path.contains("uuid=3f2a-test-uuid")
                && req.path.contains("id=FILEID")
            {
                let mut r = file(&d, req, Some("big-archive.bin"));
                r.headers
                    .push(("Set-Cookie", "download_warning_x=1; Path=/".into()));
                r
            } else if req.path.starts_with("/download?") {
                page(b"<html>missing confirm</html>".to_vec())
            } else {
                Reply {
                    status: 404,
                    headers: vec![],
                    body: vec![],
                }
            }
        })
    })
    .await;
    let env = Env::new();
    assert_eq!(
        download(&env, "a", &format!("{base}/file/d/FILEID/view?usp=sharing"))
            .await
            .unwrap(),
        Outcome::Completed
    );
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.name, "big-archive.bin");
    assert_eq!(
        row.url,
        format!("{base}/file/d/FILEID/view?usp=sharing"),
        "the stored link stays the share link"
    );
    assert_eq!(std::fs::read(row.final_path.unwrap()).unwrap(), *d);
    let reqs = seen.lock().unwrap();
    assert!(reqs
        .iter()
        .any(|r| r.path.starts_with("/uc?export=download&id=FILEID")));
    // the range engine (not the resolver) fetched the body with a Range request
    assert!(
        reqs.iter()
            .filter(|r| r.range.is_some() && r.path.starts_with("/download?"))
            .count()
            >= 1
    );
}

#[tokio::test]
async fn drive_open_and_uc_link_shapes_work() {
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let d2 = Arc::clone(&d);
    let base = site_server("drive", move |_| {
        let d = Arc::clone(&d2);
        Arc::new(move |req: &Req| {
            if req.path.starts_with("/uc?") && req.path.contains("id=XYZ") {
                file(&d, req, Some("small.bin"))
            } else {
                Reply {
                    status: 404,
                    headers: vec![],
                    body: vec![],
                }
            }
        })
    })
    .await;
    for (i, link) in [
        format!("{base}/open?id=XYZ"),
        format!("{base}/uc?id=XYZ&export=download"),
    ]
    .iter()
    .enumerate()
    {
        let env = Env::new();
        assert_eq!(
            download(&env, "a", link).await.unwrap(),
            Outcome::Completed,
            "{i}"
        );
        assert_eq!(env.db.get_download("a").unwrap().unwrap().name, "small.bin");
    }
}

#[tokio::test]
async fn drive_private_file_says_sign_in_required() {
    let _g = ENV_LOCK.lock().await;
    let base = site_server("drive", |_| {
        Arc::new(|req: &Req| {
            if req.path.starts_with("/uc?") {
                redirect("/ServiceLogin?continue=x")
            } else {
                page(b"<html><body>Sign in to continue</body></html>".to_vec())
            }
        })
    })
    .await;
    let env = Env::new();
    let err = download(&env, "a", &format!("{base}/file/d/PRIV/view"))
        .await
        .unwrap_err();
    assert!(format!("{err:#}").contains("sign in required"), "{err:#}");
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.status, "failed");
    assert!(dir_is_empty(&env.dir.join("dl")));
}

#[tokio::test]
async fn drive_quota_page_and_not_found_are_clear_errors() {
    let _g = ENV_LOCK.lock().await;
    let base = site_server("drive", |_| {
        Arc::new(|req: &Req| {
            if req.path.contains("id=QUOTA") {
                page(fixture("drive_quota_exceeded.html", ""))
            } else {
                Reply {
                    status: 404,
                    headers: vec![("Content-Type", "text/html".into())],
                    body: b"nope".to_vec(),
                }
            }
        })
    })
    .await;
    let env = Env::new();
    let err = download(&env, "a", &format!("{base}/open?id=QUOTA"))
        .await
        .unwrap_err();
    assert!(format!("{err:#}").contains("quota"), "{err:#}");
    let err = download(&env, "b", &format!("{base}/open?id=GONE"))
        .await
        .unwrap_err();
    assert!(format!("{err:#}").contains("does not exist"), "{err:#}");
}

#[tokio::test]
async fn drive_form_pointing_elsewhere_is_not_followed() {
    let _g = ENV_LOCK.lock().await;
    let base = site_server("drive", |_| {
        Arc::new(|_req: &Req| {
            page(br#"<form id="download-form" action="http://127.0.0.1:1/steal" method="get"><input type="hidden" name="id" value="X"></form>"#.to_vec())
        })
    })
    .await;
    let env = Env::new();
    let err = download(&env, "a", &format!("{base}/open?id=X"))
        .await
        .unwrap_err();
    assert!(
        format!("{err:#}").contains("did not give a file"),
        "{err:#}"
    );
}

#[tokio::test]
async fn dropbox_share_link_gets_dl_1() {
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let d2 = Arc::clone(&d);
    let base = site_server("dropbox", move |_| {
        let d = Arc::clone(&d2);
        Arc::new(move |req: &Req| {
            if req.path.contains("dl=1") && req.path.contains("rlkey=k1") {
                file(&d, req, None)
            } else {
                page(b"<html>preview page</html>".to_vec())
            }
        })
    })
    .await;
    let env = Env::new();
    assert_eq!(
        download(
            &env,
            "a",
            &format!("{base}/scl/fi/abc/photos.bin?rlkey=k1&dl=0")
        )
        .await
        .unwrap(),
        Outcome::Completed
    );
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.name, "photos.bin");
    assert_eq!(std::fs::read(row.final_path.unwrap()).unwrap(), *d);
}

#[tokio::test]
async fn onedrive_short_link_goes_through_the_shares_api() {
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let d2 = Arc::clone(&d);
    let seen: Arc<Mutex<Vec<String>>> = Default::default();
    let s2 = Arc::clone(&seen);
    let base = site_server("onedrive", move |base| {
        let (d, base, seen) = (Arc::clone(&d2), base.to_string(), Arc::clone(&s2));
        Arc::new(move |req: &Req| {
            seen.lock().unwrap().push(req.path.clone());
            if req.path.starts_with("/short/") {
                redirect(&format!("{base}/redir?resid=ABC&authkey=k"))
            } else if req.path.starts_with("/v1.0/shares/u!") && req.path.ends_with("/root/content")
            {
                redirect(&format!("{base}/cdn/holiday.bin"))
            } else if req.path.starts_with("/cdn/") {
                file(&d, req, Some("holiday.bin"))
            } else {
                page(b"<html>login</html>".to_vec())
            }
        })
    })
    .await;
    let env = Env::new();
    assert_eq!(
        download(&env, "a", &format!("{base}/short/abc"))
            .await
            .unwrap(),
        Outcome::Completed
    );
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.name, "holiday.bin");
    assert_eq!(std::fs::read(row.final_path.unwrap()).unwrap(), *d);
    let api = seen
        .lock()
        .unwrap()
        .iter()
        .find(|p| p.starts_with("/v1.0/shares/u!"))
        .cloned()
        .unwrap();
    let enc = api
        .strip_prefix("/v1.0/shares/u!")
        .unwrap()
        .strip_suffix("/root/content")
        .unwrap();
    use base64::Engine as _;
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(enc)
        .unwrap();
    assert_eq!(
        String::from_utf8(decoded).unwrap(),
        format!("{base}/redir?resid=ABC&authkey=k")
    );
}

#[tokio::test]
async fn mediafire_download_button_is_followed_in_both_markups() {
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    for scrambled in [false, true] {
        let d2 = Arc::clone(&d);
        let base = site_server("mediafire", move |base| {
            let (d, base) = (Arc::clone(&d2), base.to_string());
            Arc::new(move |req: &Req| {
                if req.path.starts_with("/file/") {
                    if scrambled {
                        use base64::Engine as _;
                        let enc = base64::engine::general_purpose::STANDARD
                            .encode(format!("{base}/dl/holiday.bin"));
                        let html = String::from_utf8(fixture("mediafire_scrambled.html", &base))
                            .unwrap()
                            .replace("SCRAMBLED", &enc);
                        page(html.into_bytes())
                    } else {
                        page(fixture("mediafire_file_page.html", &base))
                    }
                } else if req.path.starts_with("/dl/") {
                    file(&d, req, None)
                } else {
                    Reply {
                        status: 404,
                        headers: vec![],
                        body: vec![],
                    }
                }
            })
        })
        .await;
        let env = Env::new();
        assert_eq!(
            download(&env, "a", &format!("{base}/file/q1/holiday.bin/file"))
                .await
                .unwrap(),
            Outcome::Completed,
            "scrambled={scrambled}"
        );
        let row = env.db.get_download("a").unwrap().unwrap();
        assert_eq!(row.name, "holiday.bin");
        assert_eq!(std::fs::read(row.final_path.unwrap()).unwrap(), *d);
    }
}

#[tokio::test]
async fn mediafire_page_without_a_button_is_a_clear_error() {
    let _g = ENV_LOCK.lock().await;
    let base = site_server("mediafire", |_| {
        Arc::new(|_r: &Req| page(fixture("mediafire_no_button.html", "")))
    })
    .await;
    let env = Env::new();
    let err = download(&env, "a", &format!("{base}/file/q1/x/file"))
        .await
        .unwrap_err();
    assert!(format!("{err:#}").contains("download button"), "{err:#}");
}

#[tokio::test]
async fn share_links_keep_the_speed_limit_and_resume_machinery() {
    // The resolved file goes through the normal range engine, so the limiter applies.
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let d2 = Arc::clone(&d);
    let base = site_server("dropbox", move |_| {
        let d = Arc::clone(&d2);
        Arc::new(move |req: &Req| file(&d, req, None))
    })
    .await;
    let env = Env::new();
    env.add("a", &format!("{base}/s/abc/limited.bin?dl=0"));
    let limiter = bystro_desktop::rate_limit::RateLimiter::new(200 * 1024);
    let t = std::time::Instant::now();
    let out = DownloadTask {
        id: "a".into(),
        connections_count: 2,
        temp_dir: env.dir.join("tmp"),
        save_dir: env.dir.join("dl"),
        request_context: Default::default(),
        limiter,
    }
    .execute(&env.db, CancellationToken::new())
    .await
    .unwrap();
    assert_eq!(out, Outcome::Completed);
    assert!(
        t.elapsed() >= std::time::Duration::from_millis(800),
        "limit not applied: {:?}",
        t.elapsed()
    );
}

#[tokio::test]
async fn fetch_meta_resolves_share_links() {
    let _g = ENV_LOCK.lock().await;
    let d = Arc::new(data(SIZE));
    let d2 = Arc::clone(&d);
    let base = site_server("dropbox", move |_| {
        let d = Arc::clone(&d2);
        Arc::new(move |req: &Req| {
            if req.path.contains("dl=1") {
                file(&d, req, Some("meta-name.bin"))
            } else {
                page(b"<html>preview</html>".to_vec())
            }
        })
    })
    .await;
    let m = bystro_desktop::meta::fetch_meta(&format!("{base}/s/abc/x?dl=0"))
        .await
        .unwrap();
    assert_eq!(m.name, "meta-name.bin");
    assert_eq!(m.size, SIZE as u64);
    assert!(m.supports_range);
}
