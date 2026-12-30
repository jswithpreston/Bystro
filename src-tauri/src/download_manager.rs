// Owns the set of running download tasks so pause / resume / delete actually control workers.

use crate::download_engine::{DownloadTask, Outcome, RequestContext};
use crate::dto::AppSettings;
use crate::rate_limit::RateLimiter;
use crate::sqlite_db::{Database, DbDownloadItem};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// How long pause / delete wait for a cancelled engine task to wind down.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// A running download: its cancellation token and the engine task, so that pause and
/// delete can wait for the task to really stop.
struct RunEntry {
    token: CancellationToken,
    handle: Option<JoinHandle<()>>,
}

#[derive(Clone)]
pub struct DownloadManager {
    db: Database,
    temp_dir: Arc<PathBuf>,
    save_dir: Arc<PathBuf>,
    running: Arc<Mutex<HashMap<String, RunEntry>>>,
    /// Browser cookies/referrer per download. Memory only: never persisted or logged,
    /// so an authenticated download cannot be resumed after Bystro restarts.
    contexts: Arc<Mutex<HashMap<String, RequestContext>>>,
    /// Global bandwidth limit shared by every worker of every download.
    limiter: RateLimiter,
    /// Downloads the browser extension took over that are already running but wait for the user
    /// to press Start or Cancel in the app's confirmation dialog. Memory only.
    awaiting: Arc<Mutex<Confirmations>>,
}

/// The "waiting for the user" registry. `fresh` lists requests the window has not yet been
/// raised for.
#[derive(Default)]
struct Confirmations {
    /// id -> who answers: the app's dialog or the browser's popup.
    pending: HashMap<String, ConfirmMode>,
    /// App-mode requests the window has not yet been raised for.
    fresh: Vec<String>,
}

/// Where the Start / Cancel answer comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmMode {
    App,
    Browser,
}

impl DownloadManager {
    pub fn new(db: Database, temp_dir: PathBuf, save_dir: PathBuf) -> Self {
        let this = Self {
            db,
            temp_dir: Arc::new(temp_dir),
            save_dir: Arc::new(save_dir),
            running: Arc::new(Mutex::new(HashMap::new())),
            contexts: Arc::new(Mutex::new(HashMap::new())),
            limiter: RateLimiter::unlimited(),
            awaiting: Arc::new(Mutex::new(Confirmations::default())),
        };
        this.limiter.set_rate(this.settings().global_speed_limit);
        this
    }

    fn confirmations(&self) -> std::sync::MutexGuard<'_, Confirmations> {
        self.awaiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Mark a running download as waiting for the user's Start / Cancel answer.
    pub fn request_confirmation(&self, id: &str) {
        self.request_confirmation_mode(id, ConfirmMode::App);
    }

    /// Like `request_confirmation`, for the given answering side. Browser-mode entries never
    /// show the app dialog nor raise the window.
    pub fn request_confirmation_mode(&self, id: &str, mode: ConfirmMode) {
        let mut c = self.confirmations();
        if c.pending.insert(id.to_string(), mode).is_none() && mode == ConfirmMode::App {
            c.fresh.push(id.to_string());
        }
    }

    /// True only for downloads waiting on the APP's dialog.
    pub fn is_awaiting_confirmation(&self, id: &str) -> bool {
        self.confirmations().pending.get(id) == Some(&ConfirmMode::App)
    }

    /// True for any download waiting on an answer (app or browser).
    pub fn is_pending_confirmation(&self, id: &str) -> bool {
        self.confirmations().pending.contains_key(id)
    }

    /// The effective save directory (the configured one when absolute, else the default).
    pub fn save_directory(&self) -> PathBuf {
        self.effective_save_dir()
    }

    /// The user pressed Start: the download simply carries on.
    pub fn confirm(&self, id: &str) {
        let mut c = self.confirmations();
        c.pending.remove(id);
        c.fresh.retain(|f| f != id);
    }

    /// True once per batch of new requests, so the window is raised once, not every tick.
    pub fn take_fresh_confirmations(&self) -> bool {
        !std::mem::take(&mut self.confirmations().fresh).is_empty()
    }

    /// The user pressed Cancel: stop the download and remove everything it wrote, including a
    /// file that already finished while the dialog was open.
    pub async fn discard(&self, id: &str) -> Result<(), String> {
        self.confirm(id);
        self.stop_and_wait(id).await;
        if let Ok(path) = self.finished_file(id) {
            std::fs::remove_file(path).ok();
        }
        self.delete(id).await
    }

    pub fn limiter(&self) -> &RateLimiter {
        &self.limiter
    }

    /// Apply saved settings to live state: the speed limit takes effect for downloads that
    /// are already running, and a higher concurrency limit starts waiting downloads.
    /// Must be called inside a Tokio runtime.
    pub fn apply_settings(&self, settings: &AppSettings) {
        self.limiter.set_rate(settings.global_speed_limit);
        self.schedule();
    }

    /// Connections for a new download: the requested number (or the setting when the caller
    /// has no preference), never above the user's `maxConnections`.
    pub fn connections_for(&self, requested: Option<usize>) -> usize {
        effective_connections(requested, self.settings().max_connections)
    }

    fn running(&self) -> std::sync::MutexGuard<'_, HashMap<String, RunEntry>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn default_settings(&self) -> AppSettings {
        AppSettings::defaults(self.save_dir.to_string_lossy().into_owned())
    }

    pub fn settings(&self) -> AppSettings {
        self.db.get_app_settings(self.default_settings())
    }

    pub fn temp_dir(&self) -> &std::path::Path {
        &self.temp_dir
    }

    pub fn is_running(&self, id: &str) -> bool {
        self.running().contains_key(id)
    }

    /// Remember browser request context for `id` (used by `start` and later resumes).
    pub fn set_request_context(&self, id: &str, ctx: RequestContext) {
        if !ctx.is_empty() {
            self.contexts
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.to_string(), ctx);
        }
    }

    pub fn forget_context(&self, id: &str) {
        crate::ftp::forget_credentials(id);
        self.contexts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
    }

    /// Queue a download (or resume one). It starts at once if a slot is free, otherwise it
    /// stays `queued` until one frees up. Must be called inside a Tokio runtime.
    pub fn start(&self, id: &str) -> Result<(), String> {
        let row = self
            .db
            .get_download(id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "download not found".to_string())?;
        if row.status == "completed" {
            return Err("download already completed".into());
        }
        match self.running().get(id) {
            // Already picked up by the scheduler (rows are `queued` from the moment they are
            // inserted), so starting again is a no-op rather than an error.
            Some(e) if !e.token.is_cancelled() => return Ok(()),
            Some(_) => return Err("download is still stopping, try again in a moment".into()),
            None => {}
        }
        self.db
            .update_status(id, "queued")
            .map_err(|e| e.to_string())?;
        self.schedule();
        Ok(())
    }

    /// Fill free slots from the queue: high priority first, then oldest first.
    /// A download that was paused or deleted while waiting is no longer `queued`, so it is
    /// never picked. Must be called inside a Tokio runtime.
    pub fn schedule(&self) {
        let settings = self.settings();
        let max = settings
            .max_simultaneous_downloads
            .clamp(1, crate::dto::MAX_SIMULTANEOUS_LIMIT);
        {
            let mut running = self.running();
            // A cancelled task is on its way out and no longer holds a slot.
            let active = running.values().filter(|e| !e.token.is_cancelled()).count();
            if active >= max {
                return;
            }
            let queued = match self.db.queued_downloads() {
                Ok(q) => q,
                Err(e) => {
                    tracing::warn!("Failed to read the download queue: {e}");
                    return;
                }
            };
            let waiting: Vec<DbDownloadItem> = queued
                .into_iter()
                .filter(|r| !running.contains_key(&r.id))
                .take(max - active)
                .collect();
            for row in waiting {
                // Mark the row first: if that fails nothing is registered or spawned, so no
                // stale `running` entry is left behind (the row stays queued for a retry).
                if let Err(e) = self.db.update_status(&row.id, "downloading") {
                    tracing::warn!("Could not mark [{}] downloading: {e}", row.id);
                    continue;
                }
                let token = CancellationToken::new();
                let id = row.id.clone();
                // Spawning does not block, so the entry and its handle appear atomically.
                let handle = self.spawn_download(row, token.clone(), settings.max_connections);
                running.insert(
                    id,
                    RunEntry {
                        token,
                        handle: Some(handle),
                    },
                );
            }
        }
    }

    fn spawn_download(
        &self,
        row: DbDownloadItem,
        token: CancellationToken,
        max_conns: usize,
    ) -> JoinHandle<()> {
        let id = row.id.clone();
        let task = DownloadTask {
            id: id.clone(),
            connections_count: effective_connections(Some(row.connections_count), max_conns),
            temp_dir: (*self.temp_dir).clone(),
            save_dir: self.effective_save_dir(),
            request_context: self
                .contexts
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&id)
                .cloned()
                .unwrap_or_default(),
            limiter: self.limiter.clone(),
        };
        let this = self.clone();
        tokio::spawn(async move {
            // One backend per kind; each returns the same Outcome (see `ftp.rs` for the contract).
            let result = match crate::kind::Kind::from_db(&row.kind) {
                crate::kind::Kind::Http => task.execute(&this.db, token).await,
                crate::kind::Kind::Ftp => crate::ftp::run(&task, &row, &this.db, token).await,
                crate::kind::Kind::Magnet | crate::kind::Kind::Torrent => {
                    crate::torrent::run(&task, &row, &this.db, token).await
                }
                crate::kind::Kind::External => {
                    crate::delegated::run(&task, &row, &this.db, token).await
                }
            };
            match result {
                Ok(Outcome::Completed) => {
                    tracing::info!("Download [{id}] finished");
                    this.forget_context(&id);
                }
                Ok(Outcome::Paused) => {
                    this.db.update_status(&id, "paused").ok();
                }
                Err(e) => {
                    let msg = crate::download_engine::with_network_hint(&format!("{e:#}"));
                    tracing::error!("Download [{id}] failed: {msg}");
                    this.db.set_failed(&id, &msg).ok();
                    this.db.log(&format!("Download [{id}] failed: {msg}")).ok();
                }
            }
            this.running().remove(&id);
            this.schedule();
        })
    }

    /// Path of a finished download, only if the file still exists inside the save directory
    /// (the configured one or the built-in default, in case the setting changed since).
    pub fn finished_file(&self, id: &str) -> Result<PathBuf, String> {
        let row = self
            .db
            .get_download(id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "download not found".to_string())?;
        if row.status != "completed" {
            return Err("the download has not finished".into());
        }
        let path = PathBuf::from(row.final_path.ok_or("no file path was recorded")?);
        crate::security::existing_path_within(&self.effective_save_dir(), &path)
            .or_else(|_| crate::security::existing_path_within(&self.save_dir, &path))
    }

    fn effective_save_dir(&self) -> PathBuf {
        let configured = PathBuf::from(self.settings().save_directory);
        if configured.is_absolute() {
            configured
        } else {
            (*self.save_dir).clone()
        }
    }

    /// Cancel the download's task (if any) and wait, bounded, for it to finish so it is no
    /// longer touching its files. Returns once the task is gone or the wait timed out.
    async fn stop_and_wait(&self, id: &str) {
        let handle = {
            let mut running = self.running();
            running.get_mut(id).and_then(|e| {
                e.token.cancel();
                e.handle.take()
            })
        };
        if let Some(handle) = handle {
            if tokio::time::timeout(STOP_TIMEOUT, handle).await.is_err() {
                tracing::warn!("Download [{id}] did not stop within {STOP_TIMEOUT:?}; continuing");
            }
        }
    }

    /// Stop the workers (progress is persisted by them) and mark the row paused.
    pub async fn pause(&self, id: &str) -> Result<(), String> {
        self.stop_and_wait(id).await;
        let result = self
            .db
            .update_status(id, "paused")
            .map_err(|e| e.to_string());
        self.schedule(); // the slot is free now
        result
    }

    /// Restart a failed download from the queue.
    pub fn retry(&self, id: &str) -> Result<(), String> {
        let row = self
            .db
            .get_download(id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "download not found".to_string())?;
        if row.status != "failed" {
            return Err(format!(
                "only failed downloads can be retried (this one is {})",
                row.status
            ));
        }
        self.start(id)
    }

    pub fn resume(&self, id: &str) -> Result<(), String> {
        self.start(id)
    }

    /// Cancel workers, remove the partial file and delete the row.
    pub async fn delete(&self, id: &str) -> Result<(), String> {
        self.confirm(id);
        self.stop_and_wait(id).await;
        self.forget_context(id);
        std::fs::remove_file(self.temp_dir.join(format!("{id}.part"))).ok();
        if let Ok(Some(row)) = self.db.get_download(id) {
            if matches!(
                crate::kind::Kind::from_db(&row.kind),
                crate::kind::Kind::Magnet | crate::kind::Kind::Torrent
            ) && row.status != "completed"
            {
                let dirs = [self.effective_save_dir(), (*self.save_dir).clone()];
                crate::torrent::discard(id, &dirs, &self.temp_dir).await;
            }
        }
        let result = self.db.delete_download(id).map_err(|e| e.to_string());
        self.schedule(); // the slot is free now
        result
    }

    /// Mark downloads interrupted by a previous run as paused so the UI can resume them.
    pub fn recover_interrupted(&self) {
        match self.db.mark_interrupted_as_paused() {
            Ok(n) if n > 0 => tracing::info!("Marked {n} interrupted download(s) as paused"),
            Ok(_) => {}
            Err(e) => tracing::warn!("Failed to recover interrupted downloads: {e}"),
        }
    }
}

/// Requested connection count (or `max` when there is no preference) limited to `1..=max`
/// and to the engine's hard cap.
pub fn effective_connections(requested: Option<usize>, max: usize) -> usize {
    let max = max.clamp(1, crate::segment_allocator::MAX_CONNECTIONS);
    requested.unwrap_or(max).clamp(1, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connections_are_capped_by_the_setting() {
        assert_eq!(effective_connections(None, 8), 8);
        assert_eq!(effective_connections(Some(16), 8), 8);
        assert_eq!(effective_connections(Some(4), 8), 4);
        assert_eq!(effective_connections(Some(0), 8), 1);
        assert_eq!(effective_connections(Some(99), 0), 1);
        assert_eq!(
            effective_connections(Some(999), 999),
            crate::segment_allocator::MAX_CONNECTIONS
        );
    }

    #[test]
    fn confirmation_modes_are_separate() {
        let dir = std::env::temp_dir().join(format!("bystro-cm-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::init(dir.join("t.db").to_str().unwrap()).unwrap();
        let m = DownloadManager::new(db, dir.join("tmp"), dir.join("dl"));
        m.request_confirmation_mode("a", ConfirmMode::App);
        m.request_confirmation_mode("b", ConfirmMode::Browser);
        assert!(m.is_awaiting_confirmation("a"));
        assert!(!m.is_awaiting_confirmation("b"));
        assert!(m.is_pending_confirmation("a") && m.is_pending_confirmation("b"));
        assert!(m.take_fresh_confirmations());
        assert!(!m.take_fresh_confirmations());
        m.request_confirmation_mode("c", ConfirmMode::Browser);
        assert!(!m.take_fresh_confirmations());
        m.confirm("a");
        m.confirm("b");
        assert!(!m.is_pending_confirmation("a") && !m.is_pending_confirmation("b"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
