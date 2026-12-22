use crate::download_manager::DownloadManager;
use crate::sqlite_db::Database;
use std::sync::Arc;

/// Shared application state managed by Tauri.
pub struct AppState {
    pub db: Database,
    pub manager: DownloadManager,
    pub rpc_token: Arc<String>,
}
