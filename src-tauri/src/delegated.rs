//! External-tool downloads: a helper program does the whole transfer.
//!
//! Two helpers are supported:
//!  * `yt-dlp` for streaming-only videos (HLS/DASH manifests and pages that only offer them),
//!  * `megatools dl` for mega.nz / mega.co.nz links.
//!
//! Contract shared by every backend: `run` returns `Outcome::Completed` when the finished
//! file or folder is in the save directory and the row is marked completed in the database
//! (`Database::set_completed`), `Outcome::Paused` when `cancel` fired, and an error
//! (the manager then marks the row failed with that message) otherwise.
//!
//! Safety: the helper runs as the user, without a shell, with every argument passed as an
//! array element and the link after `--`. Its output is untrusted text: it is only parsed for
//! numbers, and any file name it produced is sanitized before the file reaches the save
//! directory. The helper works in `<temp_dir>/<id>/` and nothing outside it is read back.
//! Pause terminates the helper's whole process group and keeps the partial files, so a
//! resume simply runs the helper again and it continues from them.

use crate::download_engine::{move_file, DownloadTask, Outcome};
use crate::security::{is_mega_url, sanitize_filename, unique_path, MEGA_MISSING_MESSAGE};
use crate::sqlite_db::{Database, DbDownloadItem};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

const TERMINATE_GRACE: Duration = Duration::from_secs(3);

pub async fn run(
    task: &DownloadTask,
    row: &DbDownloadItem,
    db: &Database,
    cancel: CancellationToken,
) -> Result<Outcome> {
    let url = reqwest::Url::parse(&row.url).map_err(|e| anyhow!("Invalid URL: {e}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        bail!(
            "Unsupported link for an external download: {}",
            url.scheme()
        );
    }
    let work = task.temp_dir.join(&task.id);
    tokio::fs::create_dir_all(&work).await?;
    let tool = if is_mega_url(&url) {
        Tool::Mega
    } else {
        Tool::YtDlp
    };
    let (bin, args) = match tool {
        Tool::Mega => {
            let bin = megatools_path().ok_or_else(|| anyhow!(MEGA_MISSING_MESSAGE))?;
            (bin, mega_args(&work, url.as_str(), task.limiter.rate()))
        }
        Tool::YtDlp => {
            let bin = ytdlp_path().ok_or_else(|| {
                anyhow!("Streaming videos need yt-dlp (sudo dnf install yt-dlp / pipx install yt-dlp) and ffmpeg.")
            })?;
            (bin, ytdlp_args(&work, url.as_str(), task.limiter.rate()))
        }
    };
    db.log(&format!(
        "Download [{}] runs {} as its downloader",
        task.id,
        match tool {
            Tool::Mega => "megatools",
            Tool::YtDlp => "yt-dlp",
        }
    ))
    .ok();
    db.update_status(&task.id, "downloading")?;

    let mut progress = Progress::default();
    let mut tail: VecDeque<String> = VecDeque::new();
    let mut cmd = Command::new(&bin);
    cmd.args(&args)
        .current_dir(&work)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd
        .spawn()
        .with_context(|| format!("could not start {}", bin.display()))?;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(256);
    if let Some(o) = child.stdout.take() {
        tokio::spawn(read_lines(o, tx.clone()));
    }
    if let Some(e) = child.stderr.take() {
        tokio::spawn(read_lines(e, tx.clone()));
    }
    drop(tx);

    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                terminate(&mut child).await;
                return Ok(Outcome::Paused);
            }
            line = rx.recv() => {
                let Some(line) = line else { break };
                let changed = match tool {
                    Tool::YtDlp => progress.feed_ytdlp(&line),
                    Tool::Mega => progress.feed_mega(&line),
                };
                if changed {
                    db.update_progress(&task.id, progress.downloaded(), progress.total()).ok();
                } else if !line.trim().is_empty() && !line.starts_with('{') {
                    tail.push_back(line);
                    if tail.len() > 12 {
                        tail.pop_front();
                    }
                }
            }
        }
    }
    let status = tokio::select! {
        _ = cancel.cancelled() => {
            terminate(&mut child).await;
            return Ok(Outcome::Paused);
        }
        s = child.wait() => s?,
    };
    if !status.success() {
        bail!("{}", failure_message(tool, &tail));
    }

    // Collect what the helper produced and move it into the save directory.
    let produced = pick_output(&work, tool).await?;
    let (final_name, size) = produced_info(&produced).await?;
    tokio::fs::create_dir_all(&task.save_dir).await?;
    let dest = unique_path(&task.save_dir, &final_name);
    move_any(&produced, &dest).await?;
    let checksum = if dest.is_file() {
        sha256_file(&dest).await.unwrap_or_default()
    } else {
        String::new()
    };
    let shown = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or(final_name);
    db.set_name(&task.id, &shown)?;
    db.set_total_size(&task.id, size)?;
    db.set_completed(&task.id, &dest.to_string_lossy(), &checksum)?;
    tokio::fs::remove_dir_all(&work).await.ok();
    db.log(&format!("Download [{}] completed: {shown}", task.id))
        .ok();
    Ok(Outcome::Completed)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    YtDlp,
    Mega,
}

// ---------------------------------------------------------------------------------------------
// Locating the helpers

fn find_in(candidates: Vec<PathBuf>) -> Option<PathBuf> {
    candidates.into_iter().find(|c| {
        if c.components().count() > 1 {
            c.is_file()
        } else {
            std::env::var_os("PATH")
                .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(c).is_file()))
        }
    })
}

/// The yt-dlp program: `BYSTRO_YTDLP` if set, else `yt-dlp` on PATH, else `~/.local/bin/yt-dlp`.
pub fn ytdlp_path() -> Option<PathBuf> {
    find_in(crate::resolver::candidates())
}

/// The megatools program: `BYSTRO_MEGATOOLS` if set, else `megatools` on PATH.
pub fn megatools_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BYSTRO_MEGATOOLS").filter(|p| !p.is_empty()) {
        let p = PathBuf::from(p);
        return p.is_file().then_some(p);
    }
    let mut v = vec![PathBuf::from("megatools")];
    if let Some(home) = std::env::var_os("HOME") {
        v.push(PathBuf::from(home).join(".local/bin/megatools"));
    }
    find_in(v)
}

// ---------------------------------------------------------------------------------------------
// Command lines (arrays, never a shell; the link is after `--`)

pub fn ytdlp_args(work: &Path, url: &str, rate_bytes_per_sec: u64) -> Vec<String> {
    let mut a: Vec<String> = [
        "--ignore-config",
        "--no-playlist",
        "--no-warnings",
        "--no-colors",
        "--newline",
        "-N",
        "4",
        "--merge-output-format",
        "mp4",
        "--progress-template",
        "download:%(progress)j",
        "-o",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    a.push(
        work.join("%(title).150B.%(ext)s")
            .to_string_lossy()
            .into_owned(),
    );
    if rate_bytes_per_sec > 0 {
        a.push("--limit-rate".into());
        a.push(rate_bytes_per_sec.to_string());
    }
    a.push("--".into());
    a.push(url.to_string());
    a
}

pub fn mega_args(work: &Path, url: &str, rate_bytes_per_sec: u64) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "dl".into(),
        "--no-ask-password".into(),
        "--path".into(),
        work.to_string_lossy().into_owned(),
    ];
    if rate_bytes_per_sec > 0 {
        // megatools takes KiB/s
        a.push(format!(
            "--limit-speed={}",
            (rate_bytes_per_sec / 1024).max(1)
        ));
    }
    a.push("--".into());
    a.push(url.to_string());
    a
}

// ---------------------------------------------------------------------------------------------
// Reading the helper's output

/// Send each line (split on \n and \r, because progress bars rewrite one line) to `tx`.
async fn read_lines<R: tokio::io::AsyncRead + Unpin>(
    mut r: R,
    tx: tokio::sync::mpsc::Sender<String>,
) {
    let mut buf = [0u8; 4096];
    let mut cur: Vec<u8> = Vec::new();
    loop {
        let n = match r.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        for &b in &buf[..n] {
            if b == b'\n' || b == b'\r' {
                if !cur.is_empty() {
                    let s = String::from_utf8_lossy(&cur).into_owned();
                    cur.clear();
                    if tx.send(s).await.is_err() {
                        return;
                    }
                }
            } else if cur.len() < 64 * 1024 {
                cur.push(b);
            }
        }
    }
    if !cur.is_empty() {
        let _ = tx.send(String::from_utf8_lossy(&cur).into_owned()).await;
    }
}

/// Download progress as reported by a helper. Several files (video then audio) are summed.
#[derive(Default, Debug)]
pub struct Progress {
    base: u64,
    cur_done: u64,
    cur_total: u64,
    cur_file: Option<String>,
    pub file_name: Option<String>,
}

impl Progress {
    pub fn downloaded(&self) -> u64 {
        self.base + self.cur_done
    }
    pub fn total(&self) -> u64 {
        if self.cur_total == 0 {
            0
        } else {
            (self.base + self.cur_total).max(self.downloaded())
        }
    }

    /// Handle one stdout line of yt-dlp. True when it was a progress record.
    pub fn feed_ytdlp(&mut self, line: &str) -> bool {
        let line = line.trim();
        if !line.starts_with('{') {
            return false;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return false;
        };
        let num = |k: &str| {
            v.get(k).and_then(|n| {
                n.as_u64()
                    .or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
            })
        };
        let Some(done) = num("downloaded_bytes") else {
            return false;
        };
        if let Some(f) = v.get("filename").and_then(Value::as_str) {
            if self.cur_file.as_deref() != Some(f) {
                if self.cur_file.is_some() {
                    // the previous stream finished: count it whole
                    self.base += self.cur_total.max(self.cur_done);
                }
                self.cur_file = Some(f.to_string());
                self.cur_done = 0;
                self.cur_total = 0;
                let leaf = f.rsplit('/').next().unwrap_or(f);
                let leaf = leaf.strip_suffix(".part").unwrap_or(leaf);
                self.file_name = Some(sanitize_filename(leaf));
            }
        }
        self.cur_done = done;
        self.cur_total = num("total_bytes")
            .or_else(|| num("total_bytes_estimate"))
            .unwrap_or(0);
        true
    }

    /// Handle one line of megatools output such as
    /// `file.bin: 12.34% - 1.2 MiB (1258291 bytes) of 9.8 MiB (1.1 MiB/s)`.
    /// The format is not documented, so this only looks for the percentage and for
    /// `<size> of <size>`; anything it cannot read is ignored.
    pub fn feed_mega(&mut self, line: &str) -> bool {
        let clean = strip_ansi(line);
        let Some((pct, rest)) = percent_in(&clean) else {
            return false;
        };
        let mut sizes = rest.split(" of ");
        let first = sizes.next().and_then(last_size);
        let total = sizes.next().and_then(first_size);
        match (first, total) {
            (Some(done), Some(total)) if total > 0 => {
                self.cur_done = done.min(total);
                self.cur_total = total;
            }
            _ => {
                if self.cur_total > 0 {
                    self.cur_done = (self.cur_total as f64 * pct / 100.0) as u64;
                } else {
                    return false;
                }
            }
        }
        true
    }
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for c in it.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Find `NN.NN%` and return the value and the text after it.
fn percent_in(s: &str) -> Option<(f64, &str)> {
    let idx = s.find('%')?;
    let head = &s[..idx];
    let start = head
        .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|i| i + 1)
        .unwrap_or(0);
    let v: f64 = head[start..].parse().ok()?;
    Some((v, &s[idx + 1..]))
}

fn unit_factor(u: &str) -> Option<f64> {
    Some(match u {
        "B" | "bytes" => 1.0,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "TiB" => 1024.0_f64.powi(4),
        _ => return None,
    })
}

fn sizes_in(s: &str) -> Vec<u64> {
    let toks: Vec<&str> = s
        .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
        .filter(|t| !t.is_empty())
        .collect();
    let mut out = Vec::new();
    for w in toks.windows(2) {
        if let (Ok(n), Some(f)) = (w[0].parse::<f64>(), unit_factor(w[1])) {
            out.push((n * f) as u64);
        }
    }
    out
}
fn first_size(s: &str) -> Option<u64> {
    sizes_in(s).first().copied()
}
fn last_size(s: &str) -> Option<u64> {
    // "<done> (<bytes> bytes)" style: the first value is the best, but a trailing speed such
    // as "(1.1 MiB/s)" never parses (unit "MiB/s"), so the first match is the done amount.
    sizes_in(s).first().copied()
}

fn failure_message(tool: Tool, tail: &VecDeque<String>) -> String {
    let who = match tool {
        Tool::YtDlp => "yt-dlp",
        Tool::Mega => "megatools",
    };
    let line = tail
        .iter()
        .rev()
        .find(|l| l.contains("ERROR") || l.contains("error"))
        .or_else(|| tail.back())
        .map(|l| {
            let one: String = l.split_whitespace().collect::<Vec<_>>().join(" ");
            one.chars().take(300).collect::<String>()
        });
    match line {
        Some(l) if l.contains("ffmpeg") && l.contains("not") => {
            format!("{who} needs ffmpeg to join the video and audio (sudo dnf install ffmpeg). {l}")
        }
        Some(l) => format!("{who} failed: {l}"),
        None => format!("{who} failed without saying why"),
    }
}

// ---------------------------------------------------------------------------------------------
// Process control

#[cfg(unix)]
fn signal_group(child: &tokio::process::Child, sig: i32) {
    if let Some(pid) = child.id() {
        // The child leads its own process group (see `process_group(0)`), so this also
        // reaches ffmpeg or other helpers it started.
        unsafe {
            libc::kill(-(pid as i32), sig);
        }
    }
}

async fn terminate(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    signal_group(child, libc::SIGTERM);
    #[cfg(not(unix))]
    child.start_kill().ok();
    if tokio::time::timeout(TERMINATE_GRACE, child.wait())
        .await
        .is_err()
    {
        #[cfg(unix)]
        signal_group(child, libc::SIGKILL);
        child.start_kill().ok();
        child.wait().await.ok();
    }
}

// ---------------------------------------------------------------------------------------------
// Collecting the result

fn is_partial(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    if n.ends_with(".part")
        || n.ends_with(".ytdl")
        || n.ends_with(".temp")
        || n.ends_with(".tmp")
        || n.starts_with(".megatools")
        || n.starts_with('.')
    {
        return true;
    }
    // yt-dlp's unmerged streams: "<title>.f137.mp4"
    let stem = n.rsplit_once('.').map(|(s, _)| s).unwrap_or(&n);
    stem.rsplit_once(".f")
        .is_some_and(|(_, d)| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit() || c == '-'))
}

/// The file or folder the helper made inside `work`: the newest finished entry, or for a
/// Mega folder the single directory. Several top-level entries are not expected from yt-dlp.
async fn pick_output(work: &Path, tool: Tool) -> Result<PathBuf> {
    let mut rd = tokio::fs::read_dir(work).await?;
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    let mut all: Vec<PathBuf> = Vec::new();
    while let Some(e) = rd.next_entry().await? {
        let name = e.file_name().to_string_lossy().into_owned();
        if is_partial(&name) {
            continue;
        }
        let md = e.metadata().await?;
        if tool == Tool::YtDlp && !md.is_file() {
            continue;
        }
        let t = md.modified().unwrap_or(std::time::UNIX_EPOCH);
        all.push(e.path());
        if best.as_ref().is_none_or(|(bt, _)| t >= *bt) {
            best = Some((t, e.path()));
        }
    }
    match (tool, all.len()) {
        (_, 0) => bail!(
            "{} finished but produced no file",
            if tool == Tool::Mega {
                "megatools"
            } else {
                "yt-dlp"
            }
        ),
        (Tool::Mega, n) if n > 1 => {
            // Several files from one link: keep them together in a folder.
            let folder = work.join("Mega download");
            tokio::fs::create_dir_all(&folder).await?;
            for p in all {
                if let Some(n) = p.file_name() {
                    move_any(&p, &folder.join(n)).await?;
                }
            }
            Ok(folder)
        }
        _ => Ok(best.map(|(_, p)| p).expect("one entry exists")),
    }
}

async fn produced_info(p: &Path) -> Result<(String, u64)> {
    let name = sanitize_filename(
        &p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    let md = tokio::fs::metadata(p).await?;
    if md.is_file() {
        return Ok((name, md.len()));
    }
    // a folder: sum of its files
    let p = p.to_path_buf();
    let size = tokio::task::spawn_blocking(move || dir_size(&p)).await?;
    Ok((name, size))
}

fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else {
        return 0;
    };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

async fn move_any(from: &Path, to: &Path) -> Result<()> {
    if from.is_file() {
        return move_file(from, to).await;
    }
    if tokio::fs::rename(from, to).await.is_ok() {
        return Ok(());
    }
    // cross-device directory move: copy then delete
    let (f, t) = (from.to_path_buf(), to.to_path_buf());
    tokio::task::spawn_blocking(move || -> Result<()> {
        copy_dir(&f, &t)?;
        std::fs::remove_dir_all(&f).ok();
        Ok(())
    })
    .await?
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dest = to.join(sanitize_filename(&e.file_name().to_string_lossy()));
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &dest)?;
        } else {
            std::fs::copy(e.path(), dest)?;
        }
    }
    Ok(())
}

async fn sha256_file(p: &Path) -> Result<String> {
    let mut f = tokio::fs::File::open(p).await?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = f.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ytdlp_arguments_are_an_array_with_the_link_last() {
        let a = ytdlp_args(Path::new("/t/id"), "https://x/v?a=1&b=2", 0);
        assert_eq!(a[a.len() - 2], "--");
        assert_eq!(a[a.len() - 1], "https://x/v?a=1&b=2");
        assert!(a.contains(&"--no-playlist".to_string()));
        assert!(!a.contains(&"--limit-rate".to_string()));
        let a = ytdlp_args(Path::new("/t/id"), "https://x/", 2048);
        let i = a.iter().position(|s| s == "--limit-rate").unwrap();
        assert_eq!(a[i + 1], "2048");
        assert!(a.iter().any(|s| s == "/t/id/%(title).150B.%(ext)s"));
    }

    #[test]
    fn mega_arguments() {
        let a = mega_args(Path::new("/t/id"), "https://mega.nz/file/x#y", 10 * 1024);
        assert_eq!(&a[..2], ["dl", "--no-ask-password"]);
        assert!(a.contains(&"--limit-speed=10".to_string()));
        assert_eq!(a.last().unwrap(), "https://mega.nz/file/x#y");
        assert_eq!(a[a.len() - 2], "--");
    }

    #[test]
    fn parses_real_ytdlp_progress_records() {
        let mut p = Progress::default();
        assert!(p.feed_ytdlp(
            r#"{"status":"downloading","downloaded_bytes":1500,"total_bytes_estimate":6000.5,"filename":"/t/id/My clip.f1.mp4.part"}"#
        ));
        assert_eq!((p.downloaded(), p.total()), (1500, 6000));
        assert_eq!(p.file_name.as_deref(), Some("My clip.f1.mp4"));
        // a second stream (audio) adds to the first
        assert!(p.feed_ytdlp(
            r#"{"downloaded_bytes":100,"total_bytes":400,"filename":"/t/id/My clip.f2.m4a.part"}"#
        ));
        assert_eq!(p.downloaded(), 6100);
        assert_eq!(p.total(), 6400);
        assert!(!p.feed_ytdlp("[download] Destination: x"));
        assert!(!p.feed_ytdlp("{not json"));
    }

    #[test]
    fn parses_megatools_style_progress_leniently() {
        let mut p = Progress::default();
        assert!(p.feed_mega(
            "\u{1b}[32;1mfile.bin\u{1b}[0m: 25.00% - 2.5 MiB (2621440 bytes) of 10 MiB (1.1 MiB/s)"
        ));
        assert_eq!(p.total(), 10 * 1024 * 1024);
        assert_eq!(p.downloaded(), 2_621_440); // 2.5 MiB
        assert!(!p.feed_mega("Downloaded file.bin"));
        assert!(!p.feed_mega("ERROR: nope"));
    }

    #[test]
    fn partial_file_names_are_skipped() {
        for n in [
            "a.mp4.part",
            "a.f137.mp4",
            "a.f251-1.webm",
            "a.mp4.ytdl",
            ".hidden",
            ".megatools.tmp.x",
        ] {
            assert!(is_partial(n), "{n}");
        }
        for n in ["a.mp4", "My.film.mp4", "x.f.mp4", "fx.mkv"] {
            assert!(!is_partial(n), "{n}");
        }
    }

    #[test]
    fn failure_messages_mention_ffmpeg() {
        let mut t = VecDeque::new();
        t.push_back("ERROR: ffmpeg not found. Please install".to_string());
        assert!(failure_message(Tool::YtDlp, &t).contains("sudo dnf install ffmpeg"));
        assert!(failure_message(Tool::Mega, &VecDeque::new()).starts_with("megatools failed"));
    }
}
