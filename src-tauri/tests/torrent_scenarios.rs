//! Torrent backend scenarios with no internet: seeds are librqbit sessions on 127.0.0.1
//! (DHT off, no trackers) that the app is pointed at via `add_initial_peer`.
//! Real swarms, DHT and trackers are NOT exercised here.

use bystro_desktop::download_manager::DownloadManager;
use bystro_desktop::sqlite_db::{Database, DbDownloadItem, NewDownload};
use bystro_desktop::{kind::Kind, torrent};
use bytes::Bytes;
use http_body_util::Full;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use librqbit::spawn_utils::BlockingSpawner;
use librqbit::{
    AddTorrent, AddTorrentOptions, CreateTorrentOptions, DhtSessionConfig, ListenerOptions,
    Session, SessionOptions,
};
use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Once, OnceLock};
use std::time::Duration;

fn rt() -> &'static tokio::runtime::Runtime {
    // One runtime for every test: the torrent engine is a process-wide singleton whose
    // background tasks must outlive any single test.
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::env::set_var("BYSTRO_TORRENT_META_TIMEOUT_SECS", "8");
        torrent::configure(torrent::Config {
            dht: false,
            lsd: false,
            listen_ports: (0, 0),
            listen_ip: "127.0.0.1".parse().unwrap(),
        });
    });
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .unwrap()
    })
}

/// Run a scenario. Scenarios are serialised: the engine has ONE session-wide download limit
/// (the app has one global limiter), so parallel tests with different limits would fight.
fn run<F: std::future::Future<Output = ()>>(f: F) {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    rt().block_on(f);
}

struct Env {
    db: Database,
    dir: PathBuf,
    manager: DownloadManager,
}

impl Env {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("bystro-tor-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
        let manager = DownloadManager::new(db.clone(), dir.join("tmp"), dir.join("dl"));
        Env { db, dir, manager }
    }
    fn save_dir(&self) -> PathBuf {
        self.dir.join("dl")
    }
    fn add(&self, id: &str, url: &str, kind: Kind) {
        self.db
            .insert_download(&NewDownload {
                id,
                name: "x",
                url,
                total_size: 0,
                category: "other",
                priority: "normal",
                connections_count: 1,
            })
            .unwrap();
        self.db.set_kind(id, kind).unwrap();
    }
    fn row(&self, id: &str) -> DbDownloadItem {
        self.db.get_download(id).unwrap().unwrap()
    }
    async fn wait_status(&self, id: &str, want: &str, secs: u64) -> DbDownloadItem {
        for _ in 0..secs * 20 {
            let r = self.row(id);
            if r.status == want {
                return r;
            }
            if r.status == "failed" && want != "failed" {
                panic!("download failed: {:?}", r.error);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("timed out waiting for {want}; row = {:?}", self.row(id));
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Seed {
    _session: Arc<Session>,
    addr: SocketAddr,
    torrent: Bytes,
    magnet: String,
}

fn pseudo_random(len: usize, seed: u8) -> Vec<u8> {
    let mut x: u32 = 0x1234_5678 ^ seed as u32;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 8) as u8
        })
        .collect()
}

/// Seed `content` (a file or a folder) from a loopback-only session and register it as a peer.
async fn seed(content: &Path) -> Seed {
    let created = librqbit::create_torrent(
        content,
        CreateTorrentOptions::default(),
        &BlockingSpawner::new(1),
    )
    .await
    .unwrap();
    let torrent = created.as_bytes().unwrap();
    let magnet = created.as_magnet().to_string();
    let out = if content.is_dir() {
        content.to_path_buf()
    } else {
        content.parent().unwrap().to_path_buf()
    };
    let session = Session::new_with_opts(
        out.clone(),
        SessionOptions {
            dht: None::<DhtSessionConfig>,
            persistence: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions {
                listen_addr: "127.0.0.1:0".parse().unwrap(),
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let h = session
        .add_torrent(
            AddTorrent::from_bytes(torrent.clone()),
            Some(AddTorrentOptions {
                overwrite: true,
                output_folder: Some(out.to_string_lossy().into_owned()),
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(30), h.wait_until_completed())
        .await
        .expect("seed should verify its own data")
        .unwrap();
    let addr = SocketAddr::new(
        "127.0.0.1".parse().unwrap(),
        session.listen_addr().unwrap().port(),
    );
    torrent::add_initial_peer(addr);
    Seed {
        _session: session,
        addr,
        torrent,
        magnet,
    }
}

fn single_file(dir: &Path, name: &str, len: usize) -> (PathBuf, Vec<u8>) {
    let data = pseudo_random(len, 1);
    let p = dir.join(name);
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(&p, &data).unwrap();
    (p, data)
}

/// Serve fixed bytes at any path of a loopback HTTP server.
async fn serve(body: Vec<u8>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/thing.torrent", listener.local_addr().unwrap());
    let body = Bytes::from(body);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let body = body.clone();
            tokio::spawn(async move {
                let svc = service_fn(move |_r: Request<hyper::body::Incoming>| {
                    let body = body.clone();
                    async move { Ok::<_, Infallible>(Response::new(Full::new(body))) }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), svc)
                    .await;
            });
        }
    });
    url
}

fn no_leftovers(save: &Path) {
    let hidden: Vec<_> = std::fs::read_dir(save)
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with(".bystro-torrent")
                })
                .collect()
        })
        .unwrap_or_default();
    assert!(hidden.is_empty(), "staging folder left behind: {hidden:?}");
}

#[test]
fn magnet_downloads_a_byte_identical_file_and_stops_seeding() {
    run(async {
        let env = Env::new();
        let src = env.dir.join("seedsrc");
        let (path, data) = single_file(&src, "movie.bin", 3 * 1024 * 1024 + 123);
        let s = seed(&path).await;

        env.add("m1", &s.magnet, Kind::Magnet);
        env.manager.start("m1").unwrap();
        let row = env.wait_status("m1", "completed", 60).await;

        let final_path = PathBuf::from(row.final_path.clone().unwrap());
        assert_eq!(final_path, env.save_dir().join("movie.bin"));
        assert_eq!(std::fs::read(&final_path).unwrap(), data);
        assert_eq!(row.name, "movie.bin");
        assert_eq!(row.total_size, data.len() as u64);
        assert_eq!(
            row.downloaded_bytes,
            data.len() as u64,
            "progress reaches 100%"
        );
        no_leftovers(&env.save_dir());

        // finished_file works and stays inside the save directory
        assert!(env.manager.finished_file("m1").is_ok());

        // Not seeding: the torrent is gone from the session ...
        assert!(!torrent::session_has("m1"));
        // ... so a fresh peer that only knows our listen address gets nothing from us.
        let leech_dir = env.dir.join("leech");
        let leech = Session::new_with_opts(
            leech_dir.clone(),
            SessionOptions {
                dht: None::<DhtSessionConfig>,
                persistence: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: None,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let h = leech
            .add_torrent(
                AddTorrent::from_bytes(s.torrent.clone()),
                Some(AddTorrentOptions {
                    overwrite: true,
                    output_folder: Some(leech_dir.to_string_lossy().into_owned()),
                    initial_peers: Some(vec![torrent::listen_addr().unwrap()]),
                    ..Default::default()
                }),
            )
            .await
            .unwrap()
            .into_handle()
            .unwrap();
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert_eq!(
            h.stats().progress_bytes,
            0,
            "nothing may be uploaded after completion"
        );
    });
}

#[test]
fn torrent_url_from_a_scripted_http_server() {
    run(async {
        let env = Env::new();
        let (path, data) = single_file(&env.dir.join("src"), "doc.pdf", 700_000);
        let s = seed(&path).await;
        let url = serve(s.torrent.to_vec()).await;

        env.add("t1", &url, Kind::Torrent);
        env.manager.start("t1").unwrap();
        let row = env.wait_status("t1", "completed", 60).await;
        assert_eq!(std::fs::read(row.final_path.unwrap()).unwrap(), data);
    });
}

#[test]
fn multi_file_torrent_produces_a_folder() {
    run(async {
        let env = Env::new();
        let root = env.dir.join("pack");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let a = pseudo_random(400_000, 2);
        let b = pseudo_random(90_000, 3);
        std::fs::write(root.join("a.bin"), &a).unwrap();
        std::fs::write(root.join("sub/b.bin"), &b).unwrap();
        let s = seed(&root).await;

        env.add("d1", &s.magnet, Kind::Magnet);
        env.manager.start("d1").unwrap();
        let row = env.wait_status("d1", "completed", 60).await;
        let folder = PathBuf::from(row.final_path.unwrap());
        assert_eq!(folder, env.save_dir().join("pack"));
        assert_eq!(std::fs::read(folder.join("a.bin")).unwrap(), a);
        assert_eq!(std::fs::read(folder.join("sub/b.bin")).unwrap(), b);
        no_leftovers(&env.save_dir());
        // open/reveal resolve a directory that is inside the save dir
        assert!(env.manager.finished_file("d1").unwrap().is_dir());

        // a recorded path outside the save dir is refused
        env.db
            .set_completed("d1", env.dir.to_str().unwrap(), "")
            .unwrap();
        assert!(env.manager.finished_file("d1").is_err());
    });
}

#[test]
fn pause_keeps_partial_data_and_resume_finishes() {
    run(async {
        let env = Env::new();
        let (path, data) = single_file(&env.dir.join("src"), "big.bin", 4 * 1024 * 1024);
        let s = seed(&path).await;
        env.manager.limiter().set_rate(400 * 1024);

        env.add("p1", &s.magnet, Kind::Magnet);
        env.manager.start("p1").unwrap();
        for _ in 0..400 {
            if env.row("p1").downloaded_bytes > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            env.row("p1").downloaded_bytes > 0,
            "should have made progress"
        );
        env.manager.pause("p1").await.unwrap();
        assert_eq!(env.row("p1").status, "paused");
        assert!(!torrent::session_has("p1"));
        assert!(
            env.save_dir().join(".bystro-torrent-p1").is_dir(),
            "partial data is kept"
        );

        env.manager.limiter().set_rate(0);
        env.manager.resume("p1").unwrap();
        let row = env.wait_status("p1", "completed", 60).await;
        assert_eq!(std::fs::read(row.final_path.unwrap()).unwrap(), data);
        no_leftovers(&env.save_dir());
    });
}

#[test]
fn delete_removes_the_row_the_session_entry_and_partial_data() {
    run(async {
        let env = Env::new();
        let (path, _) = single_file(&env.dir.join("src"), "gone.bin", 4 * 1024 * 1024);
        let s = seed(&path).await;
        env.manager.limiter().set_rate(300 * 1024);
        env.add("x1", &s.magnet, Kind::Magnet);
        env.manager.start("x1").unwrap();
        for _ in 0..400 {
            if env.save_dir().join(".bystro-torrent-x1").is_dir()
                && env.row("x1").downloaded_bytes > 0
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        env.manager.delete("x1").await.unwrap();
        assert!(env.db.get_download("x1").unwrap().is_none());
        assert!(!torrent::session_has("x1"));
        no_leftovers(&env.save_dir());
        env.manager.limiter().set_rate(0);
    });
}

/// Bencode a v1 torrent by hand (zeroed piece hashes: it is only ever parsed, never fetched).
fn hand_torrent(name: &[u8], files: &[(&[&[u8]], u64)]) -> Vec<u8> {
    let total: u64 = files.iter().map(|f| f.1).sum();
    let pieces = total.div_ceil(16384).max(1) as usize;
    let mut o = Vec::new();
    o.extend_from_slice(b"d4:infod5:filesl");
    for (path, len) in files {
        o.extend_from_slice(format!("d6:lengthi{len}e4:pathl").as_bytes());
        for p in *path {
            o.extend_from_slice(format!("{}:", p.len()).as_bytes());
            o.extend_from_slice(p);
        }
        o.extend_from_slice(b"ee");
    }
    o.push(b'e');
    o.extend_from_slice(format!("4:name{}:", name.len()).as_bytes());
    o.extend_from_slice(name);
    o.extend_from_slice(format!("12:piece lengthi16384e6:pieces{}:", pieces * 20).as_bytes());
    o.extend(std::iter::repeat_n(0u8, pieces * 20));
    o.extend_from_slice(b"ee");
    o
}

#[test]
fn hostile_file_names_are_refused_before_anything_is_written() {
    run(async {
        let env = Env::new();
        let cases: Vec<(&str, Vec<u8>)> = vec![
            (
                "dotdot",
                hand_torrent(b"ok", &[(&[b"..", b"..", b"evil"], 10)]),
            ),
            ("nul", hand_torrent(b"ok", &[(&[b"a\0b"], 10)])),
            ("slash", hand_torrent(b"ok", &[(&[b"/etc/passwd"], 10)])),
            ("name", hand_torrent(b"../../x", &[(&[b"f"], 10)])),
        ];
        for (id, bytes) in cases {
            let url = serve(bytes).await;
            env.add(id, &url, Kind::Torrent);
            env.manager.start(id).unwrap();
            let row = env.wait_status(id, "failed", 30).await;
            assert!(row.error.is_some(), "{id}");
        }
        let created: Vec<_> = std::fs::read_dir(env.save_dir())
            .map(|d| d.filter_map(|e| e.ok()).collect())
            .unwrap_or_default();
        assert!(created.is_empty(), "nothing may be created: {created:?}");
        assert!(!env.dir.join("evil").exists());
    });
}

#[test]
fn magnet_without_metadata_fails_with_a_clear_message() {
    run(async {
        let env = Env::new();
        let (path, _) = single_file(&env.dir.join("src"), "a.bin", 20_000);
        let s = seed(&path).await; // a live peer that does not have the torrent below
        torrent::add_initial_peer(s.addr);
        env.add(
            "n1",
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
            Kind::Magnet,
        );
        env.db.set_name("n1", "magnet download").unwrap(); // what a dn-less link is named
        env.manager.start("n1").unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(env.row("n1").name, torrent::FETCHING_NAME);
        let row = env.wait_status("n1", "failed", 40).await;
        let msg = row.error.unwrap();
        assert!(msg.contains("No torrent metadata received"), "{msg}");
    });
}

#[test]
fn add_local_torrent_validates_the_file() {
    run(async {
        let env = Env::new();
        let (path, data) = single_file(&env.dir.join("src"), "local.bin", 300_000);
        let s = seed(&path).await;
        let tf = env.dir.join("local.torrent");
        std::fs::write(&tf, &s.torrent).unwrap();

        // rejected inputs
        let junk = env.dir.join("junk.torrent");
        std::fs::write(&junk, b"hello").unwrap();
        assert!(torrent::add_local_torrent(&env.db, &env.manager, &junk).is_err());
        assert!(torrent::add_local_torrent(&env.db, &env.manager, &env.dir).is_err());
        let big = env.dir.join("big.torrent");
        std::fs::write(&big, vec![b'd'; torrent::MAX_TORRENT_BYTES + 1]).unwrap();
        assert!(torrent::add_local_torrent(&env.db, &env.manager, &big).is_err());
        assert!(env.db.get_all_downloads().unwrap().is_empty());

        let id = torrent::add_local_torrent(&env.db, &env.manager, &tf).unwrap();
        assert_eq!(env.row(&id).kind, "torrent");
        let row = env.wait_status(&id, "completed", 60).await;
        assert_eq!(std::fs::read(row.final_path.unwrap()).unwrap(), data);
    });
}

#[test]
fn launch_arguments_add_magnets_and_torrent_files_only() {
    run(async {
        let env = Env::new();
        let (path, _) = single_file(&env.dir.join("src"), "l.bin", 50_000);
        let s = seed(&path).await;
        let (path2, _) = single_file(&env.dir.join("src2"), "l2.bin", 40_000);
        let s2 = seed(&path2).await;
        let tf = env.dir.join("arg.torrent");
        std::fs::write(&tf, &s2.torrent).unwrap();
        let args = vec![
            "bystro-desktop".to_string(),
            "--weird-flag".to_string(),
            s.magnet.clone(),
            tf.to_string_lossy().into_owned(),
            "magnet:?dn=no-hash".to_string(),
        ];
        let ids = torrent::handle_launch_args(&env.db, &env.manager, &args);
        assert_eq!(ids.len(), 2);
        for id in ids {
            env.wait_status(&id, "completed", 60).await;
        }
    });
}
