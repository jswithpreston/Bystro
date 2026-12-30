//! Torrent and magnet downloads, backed by the pure-Rust `librqbit` client.
//!
//! Contract shared by every backend: `run` returns `Outcome::Completed` when the finished
//! file or folder is in the save directory and the row is marked completed in the database
//! (`Database::set_completed`), `Outcome::Paused` when `cancel` fired, and an error
//! (the manager then marks the row failed with that message) otherwise.
//!
//! Design decisions:
//! * One lazily created `Session` per app. No session persistence: Bystro's own database is
//!   the single source of truth. After a restart interrupted rows are `paused`; resuming
//!   re-adds the torrent and librqbit hash-checks the partial data and continues. Persisting
//!   librqbit's state as well would duplicate that and would auto-resume torrents behind the
//!   download queue's back (and keep seeding them).
//! * Data is downloaded into a hidden staging folder `<save dir>/.bystro-torrent-<id>` and
//!   moved to its final, collision-free name only when complete. Pause keeps the staging
//!   folder, delete removes it.
//! * Metadata is validated before any byte is written: a magnet is first resolved in
//!   `list_only` mode, and every file name component is checked (see `inspect_torrent`).
//! * Bystro does NOT seed after completion: the torrent is removed from the session (so no
//!   peer can be served from it) before the files are moved. While downloading, BitTorrent's
//!   normal piece exchange still uploads pieces to peers; an "upload while seeding" setting
//!   is out of scope.

use crate::download_engine::{DownloadTask, Outcome};
use crate::kind::Kind;
use crate::security::{sanitize_filename, unique_path};
use crate::sqlite_db::{Database, DbDownloadItem};
use anyhow::{anyhow, bail, Context, Result};
use bytes::Bytes;
use futures_util::StreamExt;
use librqbit::api::TorrentIdOrHash;
use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ListenerOptions, Session,
    SessionOptions, TorrentStatsState,
};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

/// Largest `.torrent` file Bystro will read or fetch.
pub const MAX_TORRENT_BYTES: usize = 10 * 1024 * 1024;
/// Shown as the download's name until a magnet's metadata is known.
pub const FETCHING_NAME: &str = "Fetching torrent metadata…";
const DEFAULT_META_TIMEOUT_SECS: u64 = 180;
const MAX_FILES: usize = 100_000;
const POLL: Duration = Duration::from_millis(500);

/// Engine settings. The defaults are the production ones; tests call `configure` first.
#[derive(Debug, Clone)]
pub struct Config {
    /// Mainline DHT (trackerless peer discovery). On in production.
    pub dht: bool,
    /// Local service discovery (multicast on the LAN).
    pub lsd: bool,
    /// Listen ports tried in order; if all are busy a random port is used. `(0, 0)` = random.
    pub listen_ports: (u16, u16),
    /// Address to listen on.
    pub listen_ip: IpAddr,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            dht: true,
            lsd: true,
            listen_ports: (6881, 6889),
            listen_ip: IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        }
    }
}

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);
static EXTRA_PEERS: Mutex<Vec<SocketAddr>> = Mutex::new(Vec::new());
static ENGINE: OnceCell<Arc<Engine>> = OnceCell::const_new();

/// Set the engine configuration. Only effective before the first torrent is started.
pub fn configure(config: Config) {
    *CONFIG.lock().unwrap_or_else(|e| e.into_inner()) = Some(config);
}

/// Always try this peer for every torrent (LAN seeds, tests). Not used by the UI.
pub fn add_initial_peer(addr: SocketAddr) {
    EXTRA_PEERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(addr);
}

fn initial_peers() -> Vec<SocketAddr> {
    EXTRA_PEERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// How long a magnet may take to produce metadata. `BYSTRO_TORRENT_META_TIMEOUT_SECS`
/// shortens it for tests.
fn meta_timeout() -> Duration {
    let secs = std::env::var("BYSTRO_TORRENT_META_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|s| *s > 0)
        .unwrap_or(DEFAULT_META_TIMEOUT_SECS);
    Duration::from_secs(secs)
}

struct Engine {
    session: Arc<Session>,
    /// download id -> librqbit torrent id, for torrents currently in the session.
    active: Mutex<HashMap<String, usize>>,
}

async fn engine(default_output: &Path) -> Result<Arc<Engine>> {
    ENGINE
        .get_or_try_init(|| async {
            let cfg = CONFIG
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .unwrap_or_default();
            let make_opts = |port: u16| SessionOptions {
                dht: cfg.dht.then(|| DhtSessionConfig {
                    persistence: None,
                    ..Default::default()
                }),
                persistence: None,
                fastresume: false,
                disable_local_service_discovery: !cfg.lsd,
                listen: Some(ListenerOptions {
                    listen_addr: SocketAddr::new(cfg.listen_ip, port),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let (lo, hi) = cfg.listen_ports;
            let mut ports: Vec<u16> = (lo..=hi.max(lo)).collect();
            if !ports.contains(&0) {
                ports.push(0);
            }
            let mut last_err = None;
            for port in ports {
                match Session::new_with_opts(default_output.to_path_buf(), make_opts(port)).await {
                    Ok(session) => {
                        return Ok(Arc::new(Engine {
                            session,
                            active: Mutex::new(HashMap::new()),
                        }));
                    }
                    Err(e) => last_err = Some(e),
                }
            }
            Err(anyhow!(
                "could not start the torrent engine: {:#}",
                last_err.unwrap_or_else(|| anyhow!("no usable port"))
            ))
        })
        .await
        .cloned()
}

impl Engine {
    fn is_tracked_by_other(&self, id: &str, tid: usize) -> bool {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|(k, v)| *v == tid && k != id)
    }

    fn track(&self, id: &str, tid: usize) {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string(), tid);
    }

    /// Remove the torrent from the session, keeping files on disk. No upload happens
    /// from a torrent that is no longer in the session.
    async fn forget(&self, id: &str) {
        let tid = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        if let Some(tid) = tid {
            if let Err(e) = self.session.delete(TorrentIdOrHash::Id(tid), false).await {
                tracing::warn!("Could not remove torrent for [{id}] from the session: {e:#}");
            }
        }
    }
}

/// What a validated `.torrent` describes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorrentSummary {
    /// Single safe path component: the file name, or the top-level folder of a multi-file torrent.
    pub name: String,
    pub total_bytes: u64,
    pub file_count: usize,
    pub multi_file: bool,
    pub info_hash: String,
}

fn check_component(c: &[u8]) -> Result<()> {
    if c.is_empty() || c == b"." || c == b".." {
        bail!("the torrent contains an unsafe file name");
    }
    if c.iter().any(|&b| b == b'/' || b == b'\\' || b < 0x20) {
        bail!("the torrent contains a file name with path separators or control characters");
    }
    Ok(())
}

/// Parse and validate `.torrent` bytes. Refuses anything whose file names could escape the
/// download folder (`..`, absolute paths, separators or NUL inside a component, empty names).
pub fn inspect_torrent(bytes: &[u8]) -> Result<TorrentSummary> {
    if bytes.is_empty() || bytes.len() > MAX_TORRENT_BYTES {
        bail!("the torrent file is empty or larger than 10 MB");
    }
    let meta = librqbit::torrent_from_bytes(bytes)
        .map_err(|e| anyhow!("this is not a valid .torrent file: {e}"))?;
    let info_hash = meta.info_hash.as_string();
    let info = meta
        .info
        .data
        .validate()
        .map_err(|e| anyhow!("the torrent is not valid: {e}"))?;
    let mut total = 0u64;
    let mut count = 0usize;
    let mut single_name = None;
    for f in info.iter_file_details() {
        count += 1;
        if count > MAX_FILES {
            bail!("the torrent has too many files");
        }
        total = total.saturating_add(f.len);
        let mut comps = 0;
        for c in f.filename.iter_components_bytes() {
            check_component(c)?;
            comps += 1;
        }
        if comps == 0 {
            bail!("the torrent contains a file without a name");
        }
        if comps == 1 {
            single_name = Some(f.filename.iter_components().next().unwrap().into_owned());
        }
    }
    let multi_file = info.info().files.is_some();
    let name = if multi_file {
        match info.info().name.as_ref() {
            Some(n) if !n.as_ref().is_empty() => {
                check_component(n.as_ref())?;
                info.name().map(|n| n.into_owned()).unwrap_or_default()
            }
            _ => format!("torrent-{}", &info_hash[..8.min(info_hash.len())]),
        }
    } else {
        single_name.ok_or_else(|| anyhow!("the torrent contains a file without a name"))?
    };
    Ok(TorrentSummary {
        name: sanitize_filename(&name),
        total_bytes: total,
        file_count: count,
        multi_file,
        info_hash,
    })
}

/// Validate a local `.torrent` the user picked: a regular file under 10 MB that parses.
pub fn read_local_torrent(path: &Path) -> Result<(Vec<u8>, TorrentSummary)> {
    let meta = std::fs::symlink_metadata(path).context("cannot read that file")?;
    if !meta.is_file() {
        bail!("that is not a regular file");
    }
    if meta.len() == 0 || meta.len() > MAX_TORRENT_BYTES as u64 {
        bail!("a .torrent file must be smaller than 10 MB");
    }
    let bytes = std::fs::read(path).context("cannot read that file")?;
    let summary = inspect_torrent(&bytes)?;
    Ok((bytes, summary))
}

fn staging_dir(save_dir: &Path, id: &str) -> PathBuf {
    save_dir.join(format!(".bystro-torrent-{id}"))
}

/// Where the bytes of a locally added `.torrent` are kept.
pub fn stored_torrent_path(temp_dir: &Path, id: &str) -> PathBuf {
    temp_dir.join(format!("{id}.torrent"))
}

/// Prefix of the URL recorded for a locally added `.torrent` (display only; the bytes are
/// read from `stored_torrent_path`).
pub const LOCAL_URL_PREFIX: &str = "file://";

async fn fetch_torrent(url: &str, cancel: &CancellationToken) -> Result<Vec<u8>> {
    let parsed = reqwest::Url::parse(url).context("invalid torrent URL")?;
    if !matches!(parsed.scheme(), "http" | "https") {
        bail!("torrent files can only be fetched over http or https");
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()?;
    let fetch = async {
        let resp = client.get(parsed).send().await?.error_for_status()?;
        if resp
            .content_length()
            .is_some_and(|l| l > MAX_TORRENT_BYTES as u64)
        {
            bail!("the torrent file is larger than 10 MB");
        }
        let mut out = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            out.extend_from_slice(&chunk?);
            if out.len() > MAX_TORRENT_BYTES {
                bail!("the torrent file is larger than 10 MB");
            }
        }
        Ok(out)
    };
    tokio::select! {
        _ = cancel.cancelled() => bail!("cancelled"),
        r = fetch => r.context("could not download the .torrent file"),
    }
}

/// Resolve a magnet link to `.torrent` bytes without writing anything to disk.
async fn resolve_magnet(engine: &Engine, magnet: &str) -> Result<(Bytes, Vec<SocketAddr>)> {
    let limit = meta_timeout();
    let attempt = async {
        // librqbit gives up as soon as it has tried every peer it knows. Without DHT/trackers
        // more peers may still show up, so keep trying until the overall limit is reached.
        loop {
            let add = engine.session.add_torrent(
                AddTorrent::from_url(magnet),
                Some(AddTorrentOptions {
                    list_only: true,
                    initial_peers: Some(initial_peers()),
                    ..Default::default()
                }),
            );
            match add.await {
                Ok(r) => return Ok(r),
                Err(e) => {
                    let msg = format!("{e:#}");
                    if msg.contains("exhausted") || msg.contains("no way to discover") {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                    return Err(e);
                }
            }
        }
    };
    let resp = match tokio::time::timeout(limit, attempt).await {
        Err(_) => bail!(
            "No torrent metadata received after {} (no peers found). Check the magnet link and your network.",
            human_duration(limit)
        ),
        Ok(Err(e)) => bail!("could not get the torrent's metadata: {e:#}"),
        Ok(Ok(r)) => r,
    };
    match resp {
        AddTorrentResponse::ListOnly(l) => Ok((l.torrent_bytes, l.seen_peers)),
        _ => bail!("unexpected response while fetching metadata"),
    }
}

fn human_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 60 && s.is_multiple_of(60) {
        format!("{} minute{}", s / 60, if s == 60 { "" } else { "s" })
    } else {
        format!("{s} seconds")
    }
}

fn limit_config(bytes_per_sec: u64) -> Option<NonZeroU32> {
    NonZeroU32::new(bytes_per_sec.min(u32::MAX as u64) as u32)
}

pub async fn run(
    task: &DownloadTask,
    row: &DbDownloadItem,
    db: &Database,
    cancel: CancellationToken,
) -> Result<Outcome> {
    let id = row.id.as_str();
    std::fs::create_dir_all(&task.save_dir).context("cannot create the save folder")?;
    let engine = engine(&task.save_dir).await?;

    // 1. The .torrent bytes (and metadata phase for magnets).
    let mut extra_trackers: Vec<String> = Vec::new();
    let mut peers = initial_peers();
    let bytes: Vec<u8> = match Kind::from_db(&row.kind) {
        Kind::Magnet => {
            // keep a name the link carries (dn=); otherwise say what is happening
            if row.name == "magnet download" || row.name.is_empty() {
                db.set_name(id, FETCHING_NAME).ok();
            }
            if let Ok(m) = librqbit::Magnet::parse(&row.url) {
                extra_trackers = m.trackers;
            }
            let resolved = tokio::select! {
                _ = cancel.cancelled() => return Ok(Outcome::Paused),
                r = resolve_magnet(&engine, &row.url) => r?,
            };
            peers.extend(resolved.1);
            resolved.0.to_vec()
        }
        _ if row.url.starts_with(LOCAL_URL_PREFIX) => {
            let p = stored_torrent_path(&task.temp_dir, id);
            std::fs::read(&p).context("the stored .torrent file is missing; add it again")?
        }
        _ => {
            tokio::select! {
                _ = cancel.cancelled() => return Ok(Outcome::Paused),
                r = fetch_torrent(&row.url, &cancel) => r?,
            }
        }
    };
    if cancel.is_cancelled() {
        return Ok(Outcome::Paused);
    }
    let summary = inspect_torrent(&bytes)?;
    db.set_name(id, &summary.name).ok();
    db.set_total_size(id, summary.total_bytes).ok();

    // 2. Add to the session, downloading into the staging folder. The global speed limit is
    // applied before the first byte moves (and re-checked on every poll below).
    let mut applied_limit = task.limiter.rate();
    engine
        .session
        .ratelimits
        .set_download_bps(limit_config(applied_limit));
    let staging = staging_dir(&task.save_dir, id);
    std::fs::create_dir_all(&staging).context("cannot create the download folder")?;
    peers.sort();
    peers.dedup();
    let response = engine
        .session
        .add_torrent(
            AddTorrent::from_bytes(bytes),
            Some(AddTorrentOptions {
                overwrite: true,
                output_folder: Some(staging.to_string_lossy().into_owned()),
                initial_peers: Some(peers),
                trackers: (!extra_trackers.is_empty()).then_some(extra_trackers),
                ratelimits: LimitsConfig::default(),
                ..Default::default()
            }),
        )
        .await
        .context("could not start the torrent")?;
    let (tid, handle) = match response {
        AddTorrentResponse::Added(tid, h) | AddTorrentResponse::AlreadyManaged(tid, h) => (tid, h),
        AddTorrentResponse::ListOnly(_) => bail!("unexpected list-only response"),
    };
    if engine.is_tracked_by_other(id, tid) {
        bail!("this torrent is already being downloaded by another entry");
    }
    engine.track(id, tid);
    if handle.is_paused() {
        engine.session.unpause(&handle).await.ok();
    }

    // 3. Progress loop.
    let mut tick = tokio::time::interval(POLL);
    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                let stats = handle.stats();
                db.update_progress(id, stats.progress_bytes, 0).ok();
                // Pause: forget the torrent, keep the partial data for the next resume.
                engine.forget(id).await;
                return Ok(Outcome::Paused);
            }
            _ = tick.tick() => {}
        }
        let rate = task.limiter.rate();
        if rate != applied_limit {
            engine
                .session
                .ratelimits
                .set_download_bps(limit_config(rate));
            applied_limit = rate;
        }
        let stats = handle.stats();
        if matches!(stats.state, TorrentStatsState::Error) {
            let msg = stats.error.unwrap_or_else(|| "unknown error".into());
            engine.forget(id).await;
            bail!("the torrent engine reported an error: {msg}");
        }
        db.update_progress(id, stats.progress_bytes, 0).ok();
        if stats.finished {
            break;
        }
    }

    // 4. Done: stop seeding (remove from the session), then move into place.
    engine.forget(id).await;
    let save_dir = task.save_dir.clone();
    let summary2 = summary.clone();
    let staging2 = staging.clone();
    let final_path = tokio::task::spawn_blocking(move || finalize(&save_dir, &staging2, &summary2))
        .await
        .context("finishing the download was interrupted")??;
    if let Some(name) = final_path.file_name().and_then(|n| n.to_str()) {
        db.set_name(id, name).ok();
    }
    db.set_completed(id, &final_path.to_string_lossy(), "")
        .context("could not record the finished download")?;
    std::fs::remove_file(stored_torrent_path(&task.temp_dir, id)).ok();
    Ok(Outcome::Completed)
}

/// Move the finished data out of the staging folder to a name that does not exist yet.
fn finalize(save_dir: &Path, staging: &Path, summary: &TorrentSummary) -> Result<PathBuf> {
    let dest = unique_path(save_dir, &summary.name);
    if summary.multi_file {
        std::fs::rename(staging, &dest).context("could not move the finished folder into place")?;
    } else {
        let src = staging.join(&summary.name);
        let src = if src.exists() {
            src
        } else {
            // sanitize_filename may have changed the on-disk name: use the only entry.
            std::fs::read_dir(staging)?
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .find(|p| p.is_file())
                .ok_or_else(|| anyhow!("the downloaded file is missing"))?
        };
        std::fs::rename(&src, &dest).context("could not move the finished file into place")?;
        std::fs::remove_dir_all(staging).ok();
    }
    Ok(dest)
}

fn insert_row(
    db: &Database,
    manager: &crate::download_manager::DownloadManager,
    id: &str,
    name: &str,
    url: &str,
    kind: Kind,
    size: u64,
) -> Result<(), String> {
    db.insert_download(&crate::sqlite_db::NewDownload {
        id,
        name,
        url,
        total_size: size,
        category: "other",
        priority: "normal",
        connections_count: manager.connections_for(None),
    })
    .map_err(|e| e.to_string())?;
    db.set_kind(id, kind).map_err(|e| e.to_string())
}

/// Add a local `.torrent` file: validates it, keeps a private copy of its bytes (so it can
/// be resumed even if the original is moved) and queues the download. Returns the new id.
/// Must be called inside a Tokio runtime.
pub fn add_local_torrent(
    db: &Database,
    manager: &crate::download_manager::DownloadManager,
    path: &Path,
) -> Result<String, String> {
    let (bytes, summary) = read_local_torrent(path).map_err(|e| format!("{e:#}"))?;
    let id = uuid::Uuid::new_v4().to_string();
    std::fs::create_dir_all(manager.temp_dir()).map_err(|e| e.to_string())?;
    std::fs::write(stored_torrent_path(manager.temp_dir(), &id), &bytes)
        .map_err(|e| format!("cannot store the torrent file: {e}"))?;
    let url = format!("{LOCAL_URL_PREFIX}{}", path.display());
    let res = insert_row(
        db,
        manager,
        &id,
        &summary.name,
        &url,
        Kind::Torrent,
        summary.total_bytes,
    )
    .and_then(|_| manager.start(&id));
    if let Err(e) = res {
        db.delete_download(&id).ok();
        std::fs::remove_file(stored_torrent_path(manager.temp_dir(), &id)).ok();
        return Err(e);
    }
    Ok(id)
}

/// Add a magnet link as the OS passes it (default-handler launch). Returns the new id.
pub fn add_magnet_link(
    db: &Database,
    manager: &crate::download_manager::DownloadManager,
    link: &str,
) -> Result<String, String> {
    let source = crate::security::validate_source(link)?;
    if source.kind != Kind::Magnet {
        return Err("not a magnet link".into());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let res = insert_row(
        db,
        manager,
        &id,
        FETCHING_NAME,
        &source.url,
        Kind::Magnet,
        0,
    )
    .and_then(|_| manager.start(&id));
    if let Err(e) = res {
        db.delete_download(&id).ok();
        return Err(e);
    }
    Ok(id)
}

/// Handle command-line arguments the OS gives Bystro when it is the default handler:
/// `magnet:` links and paths to `.torrent` files. Everything else is ignored. Returns the
/// ids that were added.
/// True when the only meaningful launch argument is the `bystro://wake` link a browser
/// extension opens to start the app: the window must then stay in the background.
pub fn is_background_wake(args: &[String]) -> bool {
    let mut wake = false;
    for a in args.iter().skip(1) {
        if a.eq_ignore_ascii_case("bystro://wake") || a.eq_ignore_ascii_case("bystro://wake/") {
            wake = true;
        } else if a.len() >= 7 && a[..7].eq_ignore_ascii_case("magnet:")
            || a.to_ascii_lowercase().ends_with(".torrent")
        {
            return false;
        }
    }
    wake
}

pub fn handle_launch_args(
    db: &Database,
    manager: &crate::download_manager::DownloadManager,
    args: &[String],
) -> Vec<String> {
    let mut ids = Vec::new();
    for arg in args.iter().skip(1).take(20) {
        let res = if arg.len() >= 7 && arg[..7].eq_ignore_ascii_case("magnet:") {
            add_magnet_link(db, manager, arg)
        } else if arg.to_ascii_lowercase().ends_with(".torrent") {
            let p = arg.strip_prefix("file://").unwrap_or(arg);
            add_local_torrent(db, manager, Path::new(p))
        } else {
            continue;
        };
        match res {
            Ok(id) => ids.push(id),
            Err(e) => {
                tracing::warn!("Ignoring launch argument: {e}");
                db.log(&format!("Could not add a launch argument: {e}"))
                    .ok();
            }
        }
    }
    ids
}

/// Whether the torrent engine currently holds a torrent for download `id`
/// (false once it was paused, finished or deleted: nothing is shared from it then).
pub fn session_has(id: &str) -> bool {
    ENGINE.get().is_some_and(|e| {
        e.active
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .contains_key(id)
    })
}

/// The address the engine accepts peers on, once it has started.
pub fn listen_addr() -> Option<SocketAddr> {
    ENGINE.get().and_then(|e| e.session.listen_addr())
}

/// Delete everything a torrent download left behind: the session entry, the staging folder
/// and the stored `.torrent`. Best effort; called by `DownloadManager::delete`.
pub async fn discard(id: &str, save_dirs: &[PathBuf], temp_dir: &Path) {
    if let Some(e) = ENGINE.get() {
        e.forget(id).await;
    }
    for dir in save_dirs {
        let staging = staging_dir(dir, id);
        if staging.is_dir() {
            std::fs::remove_dir_all(&staging).ok();
        }
    }
    std::fs::remove_file(stored_torrent_path(temp_dir, id)).ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn background_wake_detection() {
        assert!(is_background_wake(&argv(&["bystro", "bystro://wake"])));
        assert!(!is_background_wake(&argv(&["bystro"])));
        assert!(!is_background_wake(&argv(&[
            "bystro",
            "bystro://wake",
            "magnet:?xt=urn:btih:abc"
        ])));
        assert!(!is_background_wake(&argv(&["bystro", "a.torrent"])));
    }

    #[test]
    fn wake_link_is_not_a_torrent_argument() {
        let dir = std::env::temp_dir().join(format!("bystro-wk-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
        let m = crate::download_manager::DownloadManager::new(
            db.clone(),
            dir.join("tmp"),
            dir.join("dl"),
        );
        assert!(handle_launch_args(&db, &m, &argv(&["bystro", "bystro://wake"])).is_empty());
    }

    fn bencode_torrent(name: &str, files: &[(&[&str], u64)]) -> Vec<u8> {
        // Minimal v1 torrent with piece hashes of zeros (never downloaded in unit tests).
        let total: u64 = files.iter().map(|f| f.1).sum();
        let pieces = total.div_ceil(16384).max(1) as usize;
        let mut out = Vec::new();
        out.extend_from_slice(b"d4:infod");
        if files.len() == 1 && files[0].0.len() == 1 {
            out.extend_from_slice(format!("6:lengthi{}e", total).as_bytes());
        } else {
            out.extend_from_slice(b"5:filesl");
            for (path, len) in files {
                out.extend_from_slice(format!("d6:lengthi{len}e4:pathl").as_bytes());
                for p in *path {
                    out.extend_from_slice(format!("{}:{}", p.len(), p).as_bytes());
                }
                out.extend_from_slice(b"ee");
            }
            out.push(b'e');
        }
        out.extend_from_slice(format!("4:name{}:{}", name.len(), name).as_bytes());
        out.extend_from_slice(b"12:piece lengthi16384e6:pieces");
        out.extend_from_slice(format!("{}:", pieces * 20).as_bytes());
        out.extend(std::iter::repeat_n(0u8, pieces * 20));
        out.extend_from_slice(b"ee");
        out
    }

    #[test]
    fn accepts_plain_torrents() {
        let single = bencode_torrent("a.bin", &[(&["a.bin"], 100)]);
        let s = inspect_torrent(&single).unwrap();
        assert_eq!(
            (s.name.as_str(), s.total_bytes, s.multi_file),
            ("a.bin", 100, false)
        );
        let multi = bencode_torrent("folder", &[(&["x", "1.txt"], 10), (&["2.txt"], 5)]);
        let s = inspect_torrent(&multi).unwrap();
        assert_eq!(
            (s.name.as_str(), s.total_bytes, s.file_count),
            ("folder", 15, 2)
        );
        assert!(s.multi_file);
    }

    #[test]
    fn refuses_hostile_names() {
        for (name, path) in [
            ("ok", vec![".."]),
            ("ok", vec!["a", ".."]),
            ("ok", vec!["."]),
            ("ok", vec!["a/b"]),
            ("ok", vec!["a\\b"]),
            ("ok", vec!["a\0b"]),
            ("ok", vec![""]),
            ("ok", vec!["/etc/passwd"]),
        ] {
            let refs: Vec<&str> = path.to_vec();
            let t = bencode_torrent(name, &[(&refs, 10), (&["z"], 1)]);
            assert!(inspect_torrent(&t).is_err(), "{path:?} should be refused");
        }
        let t = bencode_torrent("../evil", &[(&["a"], 10), (&["b"], 1)]);
        assert!(inspect_torrent(&t).is_err());
        let t = bencode_torrent("a/../b", &[(&["a"], 10)]);
        assert!(inspect_torrent(&t).is_err());
    }

    #[test]
    fn refuses_garbage_and_huge_input() {
        assert!(inspect_torrent(b"not bencode").is_err());
        assert!(inspect_torrent(b"").is_err());
        assert!(inspect_torrent(&vec![b'x'; MAX_TORRENT_BYTES + 1]).is_err());
    }

    #[test]
    fn meta_timeout_default_and_override() {
        assert_eq!(human_duration(Duration::from_secs(180)), "3 minutes");
        assert_eq!(human_duration(Duration::from_secs(2)), "2 seconds");
        assert_eq!(limit_config(0), None);
        assert!(limit_config(u64::MAX).is_some());
    }
}
