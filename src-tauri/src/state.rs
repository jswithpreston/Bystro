use crate::sqlite_db::Database;
use std::sync::Arc;
use tokio::sync::Mutex;

/// Shared application state managed by Tauri.
pub struct AppState {
    pub db: Arc<Mutex<Database>>,
}