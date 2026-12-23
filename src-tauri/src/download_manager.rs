// Owns the set of running download tasks so pause / resume / delete actually control workers.

use crate::download_engine::{DownloadTask, Outcome, RequestContext};
use crate::dto::AppSettings;
use crate::sqlite_db::Database;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct DownloadManager {
    db: Database,
    temp_dir: Arc<PathBuf>,
    save_dir: Arc<PathBuf>,
    running: Arc<Mutex<HashMap<String, CancellationToken>>>,
    /// Browser cookies/referrer per download. Memory only: never persisted or logged,
    /// so an authenticated download cannot be resumed after Bystro restarts.
    contexts: Arc<Mutex<HashMap<String, RequestContext>>>,
}

impl DownloadManager {
    pub fn new(db: Database, temp_dir: PathBuf, save_dir: PathBuf) -> Self {
        Self {
            db,
            temp_dir: Arc::new(temp_dir),
            save_dir: Arc::new(save_dir),
            running: Arc::new(Mutex::new(HashMap::new())),
            contexts: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn running(&self) -> std::sync::MutexGuard<'_, HashMap<String, CancellationToken>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn default_settings(&self) -> AppSettings {
        AppSettings::defaults(self.save_dir.to_string_lossy().into_owned())
    }

    pub fn settings(&self) -> AppSettings {
        self.db.get_app_settings(self.default_settings())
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
        self.contexts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
    }

    /// Start (or resume) a download. Must be called inside a Tokio runtime.
    pub fn start(&self, id: &str) -> Result<(), String> {
        let row = self
            .db
            .get_download(id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "download not found".to_string())?;
        if row.status == "completed" {
            return Err("download already completed".into());
        }
        let token = CancellationToken::new();
        {
            let mut running = self.running();
            if running.contains_key(id) {
                return Err("download is already running".into());
            }
            running.insert(id.to_string(), token.clone());
        }
        self.db
            .update_status(id, "downloading")
            .map_err(|e| e.to_string())?;

        let task = DownloadTask {
            id: id.to_string(),
            connections_count: row.connections_count,
            temp_dir: (*self.temp_dir).clone(),
            save_dir: self.effective_save_dir(),
            request_context: self
                .contexts
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(id)
                .cloned()
                .unwrap_or_default(),
        };
        let this = self.clone();
        let id = id.to_string();
        tokio::spawn(async move {
            match task.execute(&this.db, token).await {
                Ok(Outcome::Completed) => {
                    tracing::info!("Download [{id}] finished");
                    this.forget_context(&id);
                }
                Ok(Outcome::Paused) => {
                    this.db.update_status(&id, "paused").ok();
                }
                Err(e) => {
                    let msg = format!("{e:#}");
                    tracing::error!("Download [{id}] failed: {msg}");
                    this.db.set_failed(&id, &msg).ok();
                    this.db.log(&format!("Download [{id}] failed: {msg}")).ok();
                }
            }
            this.running().remove(&id);
        });
        Ok(())
    }

    fn effective_save_dir(&self) -> PathBuf {
        let configured = PathBuf::from(self.settings().save_directory);
        if configured.is_absolute() {
            configured
        } else {
            (*self.save_dir).clone()
        }
    }

    /// Stop the workers (progress is persisted by them) and mark the row paused.
    pub fn pause(&self, id: &str) -> Result<(), String> {
        if let Some(token) = self.running().get(id) {
            token.cancel();
        }
        self.db
            .update_status(id, "paused")
            .map_err(|e| e.to_string())
    }

    pub fn resume(&self, id: &str) -> Result<(), String> {
        self.start(id)
    }

    /// Cancel workers, remove the partial file and delete the row.
    pub fn delete(&self, id: &str) -> Result<(), String> {
        if let Some(token) = self.running().get(id) {
            token.cancel();
        }
        self.forget_context(id);
        std::fs::remove_file(self.temp_dir.join(format!("{id}.part"))).ok();
        self.db.delete_download(id).map_err(|e| e.to_string())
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
