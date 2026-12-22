// Tauri IPC commands. Every argument is validated here; the webview is not trusted.

use crate::security::{clamp_connections, name_from_url, sanitize_filename, validate_url};
use crate::sqlite_db::NewDownload;
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
pub struct CreateDownloadReq {
    pub url: String,
    #[serde(default)]
    pub name: String,
    /// Advisory only: the engine takes the real size from the server.
    #[serde(default)]
    pub size: u64,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default = "default_priority")]
    pub priority: String,
    #[serde(default = "default_connections", alias = "connectionsCount")]
    pub connections_count: usize,
}

fn default_category() -> String {
    "other".into()
}
fn default_priority() -> String {
    "normal".into()
}
fn default_connections() -> usize {
    16
}

const PRIORITIES: &[&str] = &["low", "normal", "high"];

#[tauri::command]
pub async fn add_download(
    state: State<'_, AppState>,
    req: CreateDownloadReq,
) -> Result<String, String> {
    let url = validate_url(&req.url)?;
    let name = if req.name.trim().is_empty() {
        name_from_url(&url)
    } else {
        sanitize_filename(&req.name)
    };
    let priority = if PRIORITIES.contains(&req.priority.as_str()) {
        req.priority.as_str()
    } else {
        "normal"
    };
    let category: String = req
        .category
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(32)
        .collect();

    let id = Uuid::new_v4().to_string();
    state
        .db
        .insert_download(&NewDownload {
            id: &id,
            name: &name,
            url: url.as_str(),
            total_size: req.size,
            category: if category.is_empty() { "other" } else { &category },
            priority,
            connections_count: clamp_connections(req.connections_count),
        })
        .map_err(|e| e.to_string())?;

    if let Err(e) = state.manager.start(&id) {
        // Do not leave an orphaned row behind if the task could not be started.
        state.db.delete_download(&id).ok();
        return Err(e);
    }
    Ok(id)
}

#[tauri::command]
pub async fn pause_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.manager.pause(&id)
}

#[tauri::command]
pub async fn resume_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.manager.resume(&id)
}

#[tauri::command]
pub async fn delete_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.manager.delete(&id)
}

#[tauri::command]
pub async fn get_state(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let downloads = state.db.get_all_downloads().map_err(|e| e.to_string())?;
    let settings = state.db.get_settings().map_err(|e| e.to_string())?;
    let logs = state.db.get_recent_logs(50).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "downloads": downloads, "settings": settings, "logs": logs }))
}

#[tauri::command]
pub async fn save_settings(
    state: State<'_, AppState>,
    settings: serde_json::Value,
) -> Result<(), String> {
    if !settings.is_object() {
        return Err("settings must be an object".into());
    }
    state.db.save_settings(&settings).map_err(|e| e.to_string())
}

/// Token the browser extension must send as `Authorization: Bearer <token>`.
#[tauri::command]
pub async fn get_rpc_token(state: State<'_, AppState>) -> Result<String, String> {
    Ok(state.rpc_token.as_ref().clone())
}
