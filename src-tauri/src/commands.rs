// Tauri IPC Commands for Bystro Desktop
// Binds React frontend to Rust Tokio async core download tasks and SQLite state.

use tauri::State;
use serde::{Deserialize, Serialize};
use crate::AppState;
use crate::download_engine::DownloadTask;

#[derive(Debug, Serialize, Deserialize)]
pub struct CreateDownloadReq {
    pub url: String,
    pub name: String,
    pub size: u64,
    pub category: String,
    pub priority: String,
    pub connections_count: usize,
}

#[tauri::command]
pub async fn add_download(
    state: State<'_, AppState>,
    req: CreateDownloadReq,
) -> Result<String, String> {
    let mut db = state.db.lock().await;
    let id = uuid::Uuid::new_v4().to_string();

    db.insert_download(&id, &req.name, &req.url, req.size, &req.category, &req.priority, req.connections_count)
        .map_err(|e| e.to_string())?;

    let db_clone = state.db.clone();
    let id_clone = id.clone();

    // Spawn download worker task in Tokio async pool
    tokio::spawn(async move {
        let task = DownloadTask::new(id_clone, req.url, req.connections_count, req.size);
        if let Err(e) = task.execute(db_clone).await {
            tracing::error!("Download execution error: {}", e);
        }
    });

    Ok(id)
}

#[tauri::command]
pub async fn pause_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let mut db = state.db.lock().await;
    db.update_status(&id, "paused").map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn resume_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let mut db = state.db.lock().await;
    db.update_status(&id, "downloading").map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let mut db = state.db.lock().await;
    db.delete_download(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_state(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let db = state.db.lock().await;
    let downloads = db.get_all_downloads().map_err(|e| e.to_string())?;
    let settings = db.get_settings().map_err(|e| e.to_string())?;
    let logs = db.get_recent_logs(50).map_err(|e| e.to_string())?;

    Ok(serde_json::json!({
        "downloads": downloads,
        "settings": settings,
        "logs": logs
    }))
}

#[tauri::command]
pub async fn run_sqlite_query(state: State<'_, AppState>, query: String) -> Result<Vec<serde_json::Value>, String> {
    let db = state.db.lock().await;
    db.execute_raw_query(&query).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_settings(state: State<'_, AppState>, settings: serde_json::Value) -> Result<(), String> {
    let mut db = state.db.lock().await;
    db.save_settings(&settings).map_err(|e| e.to_string())
}
