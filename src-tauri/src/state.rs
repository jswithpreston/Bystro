use crate::download_manager::DownloadManager;
use crate::dto::SpeedTracker;
use crate::rpc_daemon::DaemonStatus;
use crate::sqlite_db::Database;
use std::sync::{Arc, Mutex};

/// Shared application state managed by Tauri.
pub struct AppState {
    pub db: Database,
    pub manager: DownloadManager,
    pub rpc_token: Arc<String>,
    pub daemon: Arc<DaemonStatus>,
    pub speeds: Arc<Mutex<SpeedTracker>>,
}
