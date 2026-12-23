// Download queue: at most `maxSimultaneousDownloads` run, the rest wait as `queued` and start
// in priority order (high, normal, low) then oldest first as slots free up.

use bystro_desktop::download_manager::DownloadManager;
use bystro_desktop::sqlite_db::{Database, NewDownload};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

const BODY: &[u8] = &[7u8; 2000];

/// A server whose response bodies are held back until the test hands out permits, so the
/// test decides exactly when each download may finish.
struct Gate {
    url: String,
    permits: Arc<Semaphore>,
    active: Arc<AtomicUsize>,
    max_active: Arc<AtomicUsize>,
    /// Paths of body requests, in the order the engine made them.
    starts: Arc<Mutex<Vec<String>>>,
}

async fn spawn_gate() -> Gate {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let permits = Arc::new(Semaphore::new(0));
    let active = Arc::new(AtomicUsize::new(0));
    let max_active = Arc::new(AtomicUsize::new(0));
    let starts = Arc::new(Mutex::new(Vec::new()));
    let (p, a, m, s) = (
        permits.clone(),
        active.clone(),
        max_active.clone(),
        starts.clone(),
    );
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let (p, a, m, s) = (p.clone(), a.clone(), m.clone(), s.clone());
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let first = req.lines().next().unwrap_or("").to_string();
                let mut parts = first.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("").to_string();
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    BODY.len()
                );
                let _ = sock.write_all(head.as_bytes()).await;
                // Only the real body transfer (HEAD and the `Range: bytes=0-0` probe are not).
                let is_body = method == "GET" && !req.to_ascii_lowercase().contains("\r\nrange:");
                if !is_body {
                    return;
                }
                s.lock().unwrap().push(path);
                let now = a.fetch_add(1, Ordering::SeqCst) + 1;
                m.fetch_max(now, Ordering::SeqCst);
                let permit = p.acquire().await.unwrap();
                permit.forget();
                let _ = sock.write_all(BODY).await;
                a.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    Gate {
        url,
        permits,
        active,
        max_active,
        starts,
    }
}

struct Env {
    dir: std::path::PathBuf,
    db: Database,
    manager: DownloadManager,
}

impl Env {
    fn new(max_simultaneous: usize) -> Self {
        let dir = std::env::temp_dir().join(format!("bystro-queue-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
        let manager = DownloadManager::new(db.clone(), dir.join("tmp"), dir.join("dl"));
        let mut settings = manager.settings();
        settings.save_directory = dir.join("dl").to_string_lossy().into_owned();
        settings.max_simultaneous_downloads = max_simultaneous;
        db.save_app_settings(&settings).unwrap();
        Self { dir, db, manager }
    }

    fn add(&self, id: &str, url: &str, priority: &str) {
        self.db
            .insert_download(&NewDownload {
                id,
                name: &format!("{id}.bin"),
                url: &format!("{url}/{id}"),
                total_size: 0,
                category: "other",
                priority,
                connections_count: 2,
            })
            .unwrap();
        // distinct creation times so "oldest first" is well defined
        std::thread::sleep(Duration::from_millis(3));
    }

    fn status(&self, id: &str) -> String {
        self.db.get_download(id).unwrap().unwrap().status
    }

    fn count(&self, status: &str) -> usize {
        self.db
            .get_all_downloads()
            .unwrap()
            .iter()
            .filter(|d| d.status == status)
            .count()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    for _ in 0..400 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timed out waiting for: {what}");
}

#[tokio::test]
async fn at_most_n_run_and_the_rest_wait_then_all_finish() {
    let gate = spawn_gate().await;
    let env = Env::new(2);
    let ids: Vec<String> = (0..5).map(|i| format!("d{i}")).collect();
    for id in &ids {
        env.add(id, &gate.url, "normal");
    }
    for id in &ids {
        env.manager.start(id).unwrap();
    }

    wait_until("two downloads transferring", || {
        gate.active.load(Ordering::SeqCst) == 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(gate.active.load(Ordering::SeqCst), 2);
    assert_eq!(env.count("downloading"), 2);
    assert_eq!(env.count("queued"), 3);

    // finishing one frees a slot for exactly one more
    gate.permits.add_permits(1);
    wait_until("first completion", || env.count("completed") == 1).await;
    wait_until("slot refilled", || {
        gate.active.load(Ordering::SeqCst) == 2 && env.count("queued") == 2
    })
    .await;

    gate.permits.add_permits(10);
    wait_until("all complete", || env.count("completed") == 5).await;
    assert_eq!(
        gate.max_active.load(Ordering::SeqCst),
        2,
        "never more than the limit at once"
    );
}

#[tokio::test]
async fn queue_starts_high_then_normal_then_low_then_oldest() {
    let gate = spawn_gate().await;
    let env = Env::new(1);
    env.add("blocker", &gate.url, "normal");
    env.manager.start("blocker").unwrap();
    wait_until("blocker running", || {
        gate.active.load(Ordering::SeqCst) == 1
    })
    .await;

    // created in this order; start order must differ from it
    for (id, prio) in [
        ("low1", "low"),
        ("norm1", "normal"),
        ("high1", "high"),
        ("norm2", "normal"),
        ("high2", "high"),
    ] {
        env.add(id, &gate.url, prio);
        env.manager.start(id).unwrap();
    }
    assert_eq!(env.count("queued"), 5);

    for expected in 2..=6 {
        gate.permits.add_permits(1);
        wait_until("next download started", || {
            gate.starts.lock().unwrap().len() == expected
        })
        .await;
    }
    gate.permits.add_permits(1);
    wait_until("all complete", || env.count("completed") == 6).await;

    let order: Vec<String> = gate.starts.lock().unwrap().clone();
    assert_eq!(
        order,
        ["blocker", "high1", "high2", "norm1", "norm2", "low1"]
            .iter()
            .map(|n| format!("/{n}"))
            .collect::<Vec<_>>()
    );
    assert_eq!(gate.max_active.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn pausing_or_deleting_a_running_download_frees_its_slot() {
    let gate = spawn_gate().await;
    let env = Env::new(1);
    for id in ["a", "b", "c"] {
        env.add(id, &gate.url, "normal");
        env.manager.start(id).unwrap();
    }
    wait_until("a running", || env.status("a") == "downloading").await;
    assert_eq!(env.status("b"), "queued");

    env.manager.pause("a").await.unwrap();
    wait_until("b took the slot", || env.status("b") == "downloading").await;
    assert_eq!(env.status("a"), "paused", "paused is not re-queued");
    assert_eq!(env.status("c"), "queued");

    env.manager.delete("b").await.unwrap();
    wait_until("c took the slot", || env.status("c") == "downloading").await;
    assert!(env.db.get_download("b").unwrap().is_none());
}

#[tokio::test]
async fn pausing_a_queued_download_keeps_it_out_of_the_queue() {
    let gate = spawn_gate().await;
    let env = Env::new(1);
    for id in ["a", "b"] {
        env.add(id, &gate.url, "normal");
        env.manager.start(id).unwrap();
    }
    wait_until("a running", || env.status("a") == "downloading").await;
    env.manager.pause("b").await.unwrap();
    gate.permits.add_permits(5);
    wait_until("a complete", || env.status("a") == "completed").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(env.status("b"), "paused");
    assert_eq!(gate.starts.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn raising_the_limit_in_settings_starts_waiting_downloads() {
    let gate = spawn_gate().await;
    let env = Env::new(1);
    for id in ["a", "b", "c"] {
        env.add(id, &gate.url, "normal");
        env.manager.start(id).unwrap();
    }
    wait_until("a running", || env.status("a") == "downloading").await;
    assert_eq!(env.count("queued"), 2);

    let mut s = env.manager.settings();
    s.max_simultaneous_downloads = 3;
    env.db.save_app_settings(&s).unwrap();
    env.manager.apply_settings(&s);
    wait_until("all three running", || env.count("downloading") == 3).await;
}

#[tokio::test]
async fn retry_only_restarts_failed_downloads() {
    let env = Env::new(3);
    env.add("x", "http://127.0.0.1:1", "normal");
    assert!(env.manager.retry("x").is_err(), "queued is not failed");
    env.db.set_failed("x", "boom").unwrap();
    env.manager.retry("x").unwrap();
    wait_until("retried download fails again (nothing listens)", || {
        let d = env.db.get_download("x").unwrap().unwrap();
        d.status == "failed" && d.error.as_deref() != Some("boom")
    })
    .await;
    assert!(env.manager.retry("missing").is_err());
}

#[tokio::test]
async fn saving_a_speed_limit_updates_the_shared_limiter() {
    let env = Env::new(3);
    assert_eq!(env.manager.limiter().rate(), 0);
    let mut s = env.manager.settings();
    s.global_speed_limit = 123_456;
    env.manager.apply_settings(&s);
    assert_eq!(env.manager.limiter().rate(), 123_456);
    s.global_speed_limit = 0;
    env.manager.apply_settings(&s);
    assert_eq!(env.manager.limiter().rate(), 0);
}
