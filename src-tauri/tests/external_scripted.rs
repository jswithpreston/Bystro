//! External-tool downloads (delegated.rs) against SCRIPTED fake helpers: a shell script plays
//! yt-dlp (`BYSTRO_YTDLP`) or megatools (`BYSTRO_MEGATOOLS`). These prove Bystro's handling of
//! progress, pause/resume, errors and the save directory. They do not prove that real Mega
//! works (it cannot be reached from here); the real yt-dlp/ffmpeg path is in external_tools.rs.

use bystro_desktop::download_manager::DownloadManager;
use bystro_desktop::kind::Kind;
use bystro_desktop::security::validate_source;
use bystro_desktop::sqlite_db::{Database, DbDownloadItem, NewDownload};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Env {
    db: Database,
    dir: PathBuf,
    manager: DownloadManager,
}

impl Env {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("bystro-ex-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
        let manager = DownloadManager::new(db.clone(), dir.join("tmp"), dir.join("dl"));
        Env { db, dir, manager }
    }
    fn script(&self, body: &str) -> PathBuf {
        let p = self.dir.join(format!("tool-{}", uuid::Uuid::new_v4()));
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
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
        self.db.set_kind(id, Kind::External).unwrap();
    }
    async fn wait(
        &self,
        id: &str,
        what: &str,
        f: impl Fn(&DbDownloadItem) -> bool,
    ) -> DbDownloadItem {
        for _ in 0..300 {
            let r = self.db.get_download(id).unwrap().unwrap();
            if f(&r) {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!(
            "timed out waiting for {what}: {:?}",
            self.db.get_download(id).unwrap()
        );
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Shell prelude: `$out` is the value after `-o`, `$d` its directory, `$url` the last argument.
const YT_PRELUDE: &str = r#"
prev=""; for a in "$@"; do if [ "$prev" = "-o" ]; then out="$a"; fi; prev="$a"; url="$a"; done
d=$(dirname "$out")
if [ -n "$BYSTRO_TEST_ARGS_OUT" ]; then printf '%s\n' "$@" > "$BYSTRO_TEST_ARGS_OUT"; fi
"#;

#[tokio::test]
async fn ytdlp_run_reports_progress_and_lands_in_the_save_dir() {
    let _g = ENV_LOCK.lock().await;
    let env = Env::new();
    let args_out = env.dir.join("args.txt");
    std::env::set_var("BYSTRO_TEST_ARGS_OUT", &args_out);
    let y = env.script(&format!(
        r#"{YT_PRELUDE}
echo "[download] Destination: $d/Clip.f1.mp4"
echo '{{"status":"downloading","downloaded_bytes":500,"total_bytes_estimate":2000.0,"filename":"'$d'/Clip.mp4.part"}}'
sleep 1
echo '{{"status":"downloading","downloaded_bytes":2000,"total_bytes":2000,"filename":"'$d'/Clip.mp4.part"}}'
printf 'VIDEODATA' > "$d/Clip: the \"title\".mp4"
printf 'x' > "$d/Clip.f137.mp4"
printf 'x' > "$d/Clip.mp4.part"
"#
    ));
    std::env::set_var("BYSTRO_YTDLP", &y);
    env.manager.limiter().set_rate(64 * 1024);
    env.add("a", "https://stream.example/watch?v=1&x=2");
    env.manager.start("a").unwrap();
    let mid = env
        .wait("a", "progress", |r| r.downloaded_bytes >= 500)
        .await;
    assert_eq!(mid.total_size, 2000);
    let row = env
        .wait("a", "completion", |r| {
            r.status == "completed" || r.status == "failed"
        })
        .await;
    assert_eq!(row.status, "completed", "{:?}", row.error);
    let path = PathBuf::from(row.final_path.unwrap());
    assert_eq!(path.parent().unwrap(), env.dir.join("dl"));
    assert_eq!(std::fs::read(&path).unwrap(), b"VIDEODATA");
    assert_eq!(
        path.file_name().unwrap().to_string_lossy(),
        "Clip the title.mp4"
    );
    assert_eq!(row.name, "Clip the title.mp4");
    // the work folder with partial leftovers is cleaned up
    assert!(!env.dir.join("tmp").join("a").exists());
    // the helper got an argument array: limit derived from the global limit, link last after `--`
    let args = std::fs::read_to_string(&args_out).unwrap();
    let lines: Vec<&str> = args.lines().collect();
    let i = lines.iter().position(|l| *l == "--limit-rate").unwrap();
    assert_eq!(lines[i + 1], "65536");
    assert_eq!(lines[lines.len() - 2], "--");
    assert_eq!(
        lines[lines.len() - 1],
        "https://stream.example/watch?v=1&x=2"
    );
    std::env::remove_var("BYSTRO_TEST_ARGS_OUT");
}

#[tokio::test]
async fn pause_terminates_the_helper_keeps_partials_and_resume_reruns_it() {
    let _g = ENV_LOCK.lock().await;
    let env = Env::new();
    let pidfile = env.dir.join("pid");
    let y = env.script(&format!(
        r#"{YT_PRELUDE}
echo $$ > "{pid}"
if [ -f "$d/state" ]; then
  printf 'DONE' > "$d/Resumed.mp4"; exit 0
fi
printf 'partial' > "$d/state"
echo '{{"downloaded_bytes":10,"total_bytes":100,"filename":"'$d'/Resumed.mp4.part"}}'
exec sleep 60
"#,
        pid = pidfile.display()
    ));
    std::env::set_var("BYSTRO_YTDLP", &y);
    env.add("a", "https://stream.example/live");
    env.manager.start("a").unwrap();
    env.wait("a", "first progress", |r| r.downloaded_bytes >= 10)
        .await;
    let pid: i32 = std::fs::read_to_string(&pidfile)
        .unwrap()
        .trim()
        .parse()
        .unwrap();

    env.manager.pause("a").await.unwrap();
    let row = env.db.get_download("a").unwrap().unwrap();
    assert_eq!(row.status, "paused");
    // process is gone and the partial state is still on disk
    assert!(unsafe { libc::kill(pid, 0) } != 0, "helper still running");
    assert!(env.dir.join("tmp/a/state").exists());

    env.manager.resume("a").unwrap();
    let row = env
        .wait("a", "completion", |r| {
            r.status == "completed" || r.status == "failed"
        })
        .await;
    assert_eq!(row.status, "completed", "{:?}", row.error);
    assert_eq!(std::fs::read(row.final_path.unwrap()).unwrap(), b"DONE");
}

#[tokio::test]
async fn helper_failure_becomes_a_clear_error_and_saves_nothing() {
    let _g = ENV_LOCK.lock().await;
    let env = Env::new();
    let y = env.script(&format!(
        "{YT_PRELUDE}\necho 'ERROR: Unsupported URL: {{}}' >&2\nexit 1"
    ));
    std::env::set_var("BYSTRO_YTDLP", &y);
    env.add("a", "https://stream.example/bad");
    env.manager.start("a").unwrap();
    let row = env.wait("a", "failure", |r| r.status == "failed").await;
    let msg = row.error.unwrap();
    assert!(
        msg.starts_with("yt-dlp failed: ERROR: Unsupported URL"),
        "{msg}"
    );
    assert!(
        !env.dir.join("dl").exists()
            || std::fs::read_dir(env.dir.join("dl"))
                .unwrap()
                .next()
                .is_none()
    );

    // exits 0 but produced nothing
    let y2 = env.script("exit 0");
    std::env::set_var("BYSTRO_YTDLP", &y2);
    env.add("b", "https://stream.example/empty");
    env.manager.start("b").unwrap();
    let row = env.wait("b", "failure", |r| r.status == "failed").await;
    assert!(row.error.unwrap().contains("produced no file"));
}

#[tokio::test]
async fn ffmpeg_missing_message_is_actionable() {
    let _g = ENV_LOCK.lock().await;
    let env = Env::new();
    let y = env.script("echo 'ERROR: Postprocessing: ffmpeg not found. Please install or provide the path using --ffmpeg-location' >&2; exit 1");
    std::env::set_var("BYSTRO_YTDLP", &y);
    env.add("a", "https://stream.example/v");
    env.manager.start("a").unwrap();
    let row = env.wait("a", "failure", |r| r.status == "failed").await;
    assert!(row.error.unwrap().contains("sudo dnf install ffmpeg"));
}

// ---------------------------------------------------------------- Mega (scripted only)

const MEGA_PRELUDE: &str = r#"
prev=""; for a in "$@"; do if [ "$prev" = "--path" ]; then d="$a"; fi; prev="$a"; url="$a"; done
if [ -n "$BYSTRO_TEST_ARGS_OUT" ]; then printf '%s\n' "$@" > "$BYSTRO_TEST_ARGS_OUT"; fi
"#;

#[tokio::test]
async fn mega_links_are_external_and_need_megatools() {
    let _g = ENV_LOCK.lock().await;
    let env = Env::new();
    let m = env.script("exit 0");
    std::env::set_var("BYSTRO_MEGATOOLS", &m);
    for link in [
        "https://mega.nz/file/AbCdEfGh#KeyKeyKey",
        "https://mega.nz/folder/AbCdEfGh#KeyKeyKey",
        "https://www.mega.co.nz/#!AbCdEfGh!KeyKeyKey",
        "https://MEGA.NZ/file/x#y",
    ] {
        let s = validate_source(link).unwrap_or_else(|e| panic!("{link}: {e}"));
        assert_eq!(s.kind, Kind::External, "{link}");
    }
    // other hosts are unaffected
    assert_eq!(
        validate_source("https://notmega.nz/file/x").unwrap().kind,
        Kind::Http
    );
    assert_eq!(
        validate_source("https://mega.nz.evil.example/file/x")
            .unwrap()
            .kind,
        Kind::Http
    );

    std::env::set_var("BYSTRO_MEGATOOLS", env.dir.join("does-not-exist"));
    let err = validate_source("https://mega.nz/file/AbCdEfGh#K").unwrap_err();
    assert_eq!(
        err,
        "Mega links need megatools (sudo dnf install megatools / sudo apt install megatools)."
    );
}

#[tokio::test]
async fn mega_file_download_with_progress_and_speed_limit() {
    let _g = ENV_LOCK.lock().await;
    let env = Env::new();
    let args_out = env.dir.join("margs.txt");
    std::env::set_var("BYSTRO_TEST_ARGS_OUT", &args_out);
    let m = env.script(&format!(
        r#"{MEGA_PRELUDE}
printf 'big.iso: 10.00%% - 1 MiB (1048576 bytes) of 10 MiB (2 MiB/s)\r' >&2
sleep 1
printf 'big.iso: 60.00%% - 6 MiB (6291456 bytes) of 10 MiB (2 MiB/s)\r' >&2
sleep 1
printf 'MEGADATA' > "$d/big.iso"
echo 'Downloaded big.iso'
"#
    ));
    std::env::set_var("BYSTRO_MEGATOOLS", &m);
    env.manager.limiter().set_rate(300 * 1024);
    env.add("m", "https://mega.nz/file/AbCdEfGh#KeyKeyKey");
    env.manager.start("m").unwrap();
    let mid = env
        .wait("m", "progress", |r| r.downloaded_bytes >= 6_291_456)
        .await;
    assert_eq!(mid.total_size, 10 * 1024 * 1024);
    let row = env
        .wait("m", "completion", |r| {
            r.status == "completed" || r.status == "failed"
        })
        .await;
    assert_eq!(row.status, "completed", "{:?}", row.error);
    assert_eq!(row.name, "big.iso");
    assert_eq!(std::fs::read(row.final_path.unwrap()).unwrap(), b"MEGADATA");
    let args = std::fs::read_to_string(&args_out).unwrap();
    let lines: Vec<&str> = args.lines().collect();
    assert_eq!(lines[0], "dl");
    assert!(lines.contains(&"--limit-speed=300"));
    assert_eq!(lines[lines.len() - 2], "--");
    assert_eq!(
        lines[lines.len() - 1],
        "https://mega.nz/file/AbCdEfGh#KeyKeyKey"
    );
    std::env::remove_var("BYSTRO_TEST_ARGS_OUT");
}

#[tokio::test]
async fn mega_folder_with_several_files_lands_in_one_folder() {
    let _g = ENV_LOCK.lock().await;
    let env = Env::new();
    let m = env.script(&format!(
        r#"{MEGA_PRELUDE}
mkdir -p "$d/Photos/sub"
printf 'A' > "$d/Photos/a.jpg"
printf 'BB' > "$d/Photos/sub/b.jpg"
"#
    ));
    std::env::set_var("BYSTRO_MEGATOOLS", &m);
    env.add("f", "https://mega.nz/folder/AbCdEfGh#KeyKeyKey");
    env.manager.start("f").unwrap();
    let row = env
        .wait("f", "completion", |r| {
            r.status == "completed" || r.status == "failed"
        })
        .await;
    assert_eq!(row.status, "completed", "{:?}", row.error);
    let dir = PathBuf::from(row.final_path.unwrap());
    assert_eq!(dir.file_name().unwrap().to_string_lossy(), "Photos");
    assert_eq!(std::fs::read(dir.join("a.jpg")).unwrap(), b"A");
    assert_eq!(std::fs::read(dir.join("sub/b.jpg")).unwrap(), b"BB");
    assert_eq!(row.total_size, 3);
}

#[tokio::test]
async fn mega_failure_message_comes_from_megatools() {
    let _g = ENV_LOCK.lock().await;
    let env = Env::new();
    let m = env.script("echo 'ERROR: Download failed for https://mega.nz/file/x: Object (typically, node or user) not found' >&2; exit 1");
    std::env::set_var("BYSTRO_MEGATOOLS", &m);
    env.add("m", "https://mega.nz/file/AbCdEfGh#KeyKeyKey");
    env.manager.start("m").unwrap();
    let row = env.wait("m", "failure", |r| r.status == "failed").await;
    assert!(row
        .error
        .unwrap()
        .starts_with("megatools failed: ERROR: Download failed"));
}
