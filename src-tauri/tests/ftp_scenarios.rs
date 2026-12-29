//! FTP backend scenarios against a real local FTP server (libunftp serving a temp dir on
//! 127.0.0.1:0). No internet, no fixed ports (the control port is ephemeral).

use async_trait::async_trait;
use bystro_desktop::download_engine::{DownloadTask, Outcome};
use bystro_desktop::ftp;
use bystro_desktop::rate_limit::RateLimiter;
use bystro_desktop::sqlite_db::{Database, NewDownload};
use libunftp::ServerBuilder;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use unftp_core::auth::{AuthenticationError, Authenticator, Credentials, Principal};
use unftp_sbe_fs::Filesystem;

const PASSWORD: &str = "s3cretPW!xyz";

fn data(len: usize, seed: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i.wrapping_mul(31).wrapping_add(seed) ^ (i >> 8)) as u8)
        .collect()
}

fn sha(d: &[u8]) -> String {
    hex::encode(Sha256::digest(d))
}

/// Accepts everyone (`None`) or only one user:password pair.
#[derive(Debug)]
struct Auth(Option<(String, String)>);

#[async_trait]
impl Authenticator for Auth {
    async fn authenticate(
        &self,
        username: &str,
        creds: &Credentials,
    ) -> Result<Principal, AuthenticationError> {
        match &self.0 {
            None => Ok(Principal {
                username: username.into(),
            }),
            Some((u, p)) => {
                if username == u && creds.password.as_deref() == Some(p.as_str()) {
                    Ok(Principal {
                        username: username.into(),
                    })
                } else {
                    Err(AuthenticationError::BadPassword)
                }
            }
        }
    }
}

struct Env {
    dir: PathBuf,
    /// The FTP root; its parent holds a `secret.txt` that must stay unreachable.
    root: PathBuf,
    db: Database,
    port: u16,
}

impl Drop for Env {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

async fn env_with(auth: Option<(String, String)>, tls: Option<(PathBuf, PathBuf)>) -> Env {
    let dir = std::env::temp_dir().join(format!("bystro-ftp-{}", uuid::Uuid::new_v4()));
    let root = dir.join("root");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(dir.join("secret.txt"), b"top secret").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let r = root.clone();
    let mut b = ServerBuilder::with_authenticator(
        Box::new(move || Filesystem::new(r.clone()).unwrap()),
        Arc::new(Auth(auth)),
    );
    if let Some((cert, key)) = tls {
        b = b.ftps(cert, key);
    }
    let server = b.build().unwrap();
    tokio::spawn(async move {
        let _ = server.listen_with_listener(listener).await;
    });
    let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
    Env {
        dir,
        root,
        db,
        port,
    }
}

async fn env() -> Env {
    env_with(None, None).await
}

impl Env {
    fn url(&self, path: &str) -> String {
        format!("ftp://127.0.0.1:{}{path}", self.port)
    }
    fn put(&self, name: &str, bytes: &[u8]) {
        std::fs::write(self.root.join(name), bytes).unwrap();
    }
    /// Queue like the real entry points do: userinfo is split off before storing.
    fn add(&self, id: &str, url: &str, name: &str) -> String {
        let (clean, creds) = ftp::split_credentials(url);
        if let Some(c) = creds {
            ftp::register_credentials(id, c);
        }
        self.db
            .insert_download(&NewDownload {
                id,
                name,
                url: &clean,
                total_size: 0,
                category: "other",
                priority: "normal",
                connections_count: 1,
            })
            .unwrap();
        clean
    }
    fn task(&self, id: &str, limiter: RateLimiter) -> DownloadTask {
        DownloadTask {
            id: id.into(),
            connections_count: 1,
            temp_dir: self.dir.join("tmp"),
            save_dir: self.dir.join("dl"),
            request_context: Default::default(),
            limiter,
        }
    }
    async fn run(&self, id: &str) -> anyhow::Result<Outcome> {
        self.run_with(id, RateLimiter::unlimited(), CancellationToken::new())
            .await
    }
    async fn run_with(
        &self,
        id: &str,
        limiter: RateLimiter,
        cancel: CancellationToken,
    ) -> anyhow::Result<Outcome> {
        let row = self.db.get_download(id).unwrap().unwrap();
        ftp::run(&self.task(id, limiter), &row, &self.db, cancel).await
    }
    fn finished(&self, id: &str) -> Vec<u8> {
        let row = self.db.get_download(id).unwrap().unwrap();
        assert_eq!(row.status, "completed");
        std::fs::read(row.final_path.unwrap()).unwrap()
    }
}

#[tokio::test]
async fn anonymous_download_is_byte_identical() {
    let e = env().await;
    let d = data(700_000, 1);
    e.put("a.bin", &d);
    e.add("t1", &e.url("/a.bin"), "a.bin");
    assert_eq!(e.run("t1").await.unwrap(), Outcome::Completed);
    assert_eq!(e.finished("t1"), d);
    let row = e.db.get_download("t1").unwrap().unwrap();
    assert_eq!(row.checksum.as_deref(), Some(sha(&d).as_str()));
    assert_eq!(row.total_size, d.len() as u64);
    assert_eq!(row.downloaded_bytes, d.len() as u64);
}

#[tokio::test]
async fn empty_name_is_taken_from_the_link_and_subfolders_work() {
    let e = env().await;
    std::fs::create_dir_all(e.root.join("pub/sub")).unwrap();
    std::fs::write(e.root.join("pub/sub/my file.txt"), b"hello").unwrap();
    e.add("t1", &e.url("/pub/sub/my%20file.txt"), "");
    assert_eq!(e.run("t1").await.unwrap(), Outcome::Completed);
    assert_eq!(e.finished("t1"), b"hello");
    assert_eq!(
        e.db.get_download("t1").unwrap().unwrap().name,
        "my file.txt"
    );
}

#[tokio::test]
async fn user_and_password_login_and_password_never_stored() {
    let e = env_with(Some(("alice".into(), PASSWORD.into())), None).await;
    let d = data(50_000, 2);
    e.put("p.bin", &d);
    let url = format!("ftp://alice:{PASSWORD}@127.0.0.1:{}/p.bin", e.port);
    let stored = e.add("t1", &url, "p.bin");
    assert!(!stored.contains(PASSWORD) && !stored.contains("alice"));
    assert_eq!(e.run("t1").await.unwrap(), Outcome::Completed);
    assert_eq!(e.finished("t1"), d);
    let row = e.db.get_download("t1").unwrap().unwrap();
    assert!(!format!("{row:?}").contains(PASSWORD));
}

#[tokio::test]
async fn wrong_password_fails_clearly_without_leaking_it() {
    let e = env_with(Some(("alice".into(), PASSWORD.into())), None).await;
    e.put("p.bin", b"x");
    let url = format!("ftp://alice:wrongPW987@127.0.0.1:{}/p.bin", e.port);
    e.add("t1", &url, "p.bin");
    let err = format!("{:#}", e.run("t1").await.unwrap_err());
    assert!(err.contains("wrong user name or password"), "{err}");
    assert!(!err.contains("wrongPW987") && !err.contains(PASSWORD));
    // what the manager would do next, and everything it could expose
    e.db.set_failed("t1", &err).unwrap();
    let row = e.db.get_download("t1").unwrap().unwrap();
    let all = format!("{row:?} {:?}", e.db.get_recent_logs(100).unwrap());
    assert!(!all.contains("wrongPW987"), "{all}");
}

#[tokio::test]
async fn missing_password_after_restart_explains_what_to_do() {
    // No credentials registered, as after an app restart: anonymous login is refused.
    let e = env_with(Some(("alice".into(), PASSWORD.into())), None).await;
    e.put("p.bin", b"x");
    e.add("t1", &e.url("/p.bin"), "p.bin");
    let err = format!("{:#}", e.run("t1").await.unwrap_err());
    assert!(err.contains("add it again"), "{err}");
}

#[tokio::test]
async fn missing_file_fails_with_a_clear_message() {
    let e = env().await;
    e.add("t1", &e.url("/nope.bin"), "nope.bin");
    let err = format!("{:#}", e.run("t1").await.unwrap_err());
    assert!(err.to_lowercase().contains("not found"), "{err}");
}

#[tokio::test]
async fn folders_are_refused() {
    let e = env().await;
    std::fs::create_dir_all(e.root.join("pub")).unwrap();
    for (i, path) in ["/pub/", "/pub", "/"].iter().enumerate() {
        let id = format!("d{i}");
        e.add(&id, &e.url(path), "x");
        let err = format!("{:#}", e.run(&id).await.unwrap_err());
        assert!(err.contains("folder"), "{path}: {err}");
    }
}

#[tokio::test]
async fn traversal_urls_cannot_leave_the_ftp_root() {
    let e = env().await;
    e.put("x.bin", b"inside");
    // Dot segments collapse before connecting: this is /x.bin.
    e.add("t1", &e.url("/a/b/../../x.bin"), "x.bin");
    assert_eq!(e.run("t1").await.unwrap(), Outcome::Completed);
    assert_eq!(e.finished("t1"), b"inside");
    // Climbing above the root lands on /secret.txt inside the root, which does not exist.
    for (i, p) in [
        "/../secret.txt",
        "/%2e%2e/secret.txt",
        "/a/../../../secret.txt",
    ]
    .iter()
    .enumerate()
    {
        let id = format!("s{i}");
        e.add(&id, &e.url(p), "secret.txt");
        assert!(e.run(&id).await.is_err(), "{p} must not succeed");
    }
    // Command injection via an encoded CRLF is refused before any connection.
    e.add("inj", &e.url("/x.bin%0d%0aDELE%20x.bin"), "x");
    assert!(e.run("inj").await.is_err());
    assert!(e.root.join("x.bin").exists());
    // The save directory only ever holds the downloaded copy.
    assert!(!e.dir.join("dl").join("secret.txt").exists());
}

#[tokio::test]
async fn speed_limit_slows_the_transfer() {
    let e = env().await;
    let d = data(300_000, 3);
    e.put("s.bin", &d);
    e.add("t1", &e.url("/s.bin"), "s.bin");
    let start = Instant::now();
    // 100 KB/s for 300 KB: at least ~2.5 s once the 0.1 s burst is used.
    let out = e
        .run_with("t1", RateLimiter::new(100_000), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(out, Outcome::Completed);
    assert!(
        start.elapsed() >= Duration::from_millis(2200),
        "took {:?}",
        start.elapsed()
    );
    assert_eq!(e.finished("t1"), d);
}

#[tokio::test]
async fn pause_mid_transfer_then_resume_gives_identical_file() {
    let e = env().await;
    let d = data(1_200_000, 4);
    e.put("big.bin", &d);
    e.add("t1", &e.url("/big.bin"), "big.bin");

    let cancel = CancellationToken::new();
    let (c2, db2) = (cancel.clone(), e.db.clone());
    tokio::spawn(async move {
        // Pause once real progress has been saved.
        for _ in 0..200 {
            if db2.get_download("t1").unwrap().unwrap().downloaded_bytes >= 100_000 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        c2.cancel();
    });
    let out = e
        .run_with("t1", RateLimiter::new(300_000), cancel)
        .await
        .unwrap();
    assert_eq!(out, Outcome::Paused);
    let part = e.dir.join("tmp").join("t1.part");
    let partial = std::fs::metadata(&part).unwrap().len();
    let saved = e.db.get_download("t1").unwrap().unwrap().downloaded_bytes;
    assert!(
        partial > 0 && (partial as usize) < d.len(),
        "partial={partial}"
    );
    assert!(
        saved > 0 && saved <= partial,
        "saved={saved} partial={partial}"
    );
    assert_eq!(&std::fs::read(&part).unwrap()[..], &d[..partial as usize]);

    // Resume (REST from the .part file): the result must still be byte-identical.
    assert_eq!(e.run("t1").await.unwrap(), Outcome::Completed);
    assert_eq!(e.finished("t1"), d);
    assert!(!part.exists());
}

#[tokio::test]
async fn cancel_before_start_pauses_without_a_file() {
    let e = env().await;
    e.put("a.bin", b"abc");
    e.add("t1", &e.url("/a.bin"), "a.bin");
    let cancel = CancellationToken::new();
    cancel.cancel();
    let out = e
        .run_with("t1", RateLimiter::unlimited(), cancel)
        .await
        .unwrap();
    assert_eq!(out, Outcome::Paused);
    assert!(
        !e.dir.join("dl").exists() || std::fs::read_dir(e.dir.join("dl")).unwrap().count() == 0
    );
}

#[tokio::test]
async fn unreachable_server_gives_a_human_error_for_meta() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l); // nothing listens here now
    let err = bystro_desktop::meta::fetch_meta(&format!("ftp://127.0.0.1:{port}/a.bin"))
        .await
        .unwrap_err();
    assert!(err.contains("Could not connect"), "{err}");
}

#[tokio::test]
async fn meta_reports_name_and_size() {
    let e = env().await;
    e.put("movie.mp4", &data(12_345, 5));
    let m = bystro_desktop::meta::fetch_meta(&e.url("/movie.mp4"))
        .await
        .unwrap();
    assert_eq!(
        (m.name.as_str(), m.size, m.supports_range),
        ("movie.mp4", 12_345, true)
    );
    assert_eq!(m.category, "videos");
    let err = bystro_desktop::meta::fetch_meta(&e.url("/missing.bin"))
        .await
        .unwrap_err();
    assert!(err.to_lowercase().contains("not found"), "{err}");
}

#[tokio::test]
#[allow(deprecated)]
async fn ftps_with_a_self_signed_certificate() {
    // Install the ring provider choice explicitly: both rustls providers may be linked in.
    let cert =
        rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string(), "localhost".into()])
            .unwrap();
    let probe = std::env::temp_dir().join(format!("bystro-ftps-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&probe).unwrap();
    let (cp, kp) = (probe.join("c.pem"), probe.join("k.pem"));
    std::fs::write(&cp, cert.cert.pem()).unwrap();
    std::fs::write(&kp, cert.key_pair.serialize_pem()).unwrap();
    let e = env_with(None, Some((cp, kp))).await;
    let d = data(80_000, 6);
    e.put("t.bin", &d);
    let url = format!("ftps://127.0.0.1:{}/t.bin", e.port);
    e.add("t1", &url, "t.bin");

    // With the normal trust store the self-signed certificate must be rejected.
    let err = format!("{:#}", e.run("t1").await.unwrap_err());
    assert!(err.contains("secure FTPS connection"), "{err}");

    // Trusting that one certificate makes the same transfer work over TLS.
    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert.cert.der().clone()).unwrap();
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    let row = e.db.get_download("t1").unwrap().unwrap();
    let out = ftp::run_with_tls_config(
        &e.task("t1", RateLimiter::unlimited()),
        &row,
        &e.db,
        CancellationToken::new(),
        Arc::new(cfg),
    )
    .await
    .unwrap();
    assert_eq!(out, Outcome::Completed);
    assert_eq!(e.finished("t1"), d);
    std::fs::remove_dir_all(probe).ok();
}
