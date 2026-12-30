// Tauri IPC commands. Every argument is validated here; the webview is not trusted.

use crate::dto::{build_dtos, db_priority, AppSettings, StateDto};
use crate::meta::{self, Meta};
use crate::security::{sanitize_filename, validate_source};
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
    /// Optional: defaults to, and is capped by, the `maxConnections` setting.
    #[serde(default, alias = "connectionsCount")]
    pub connections_count: Option<usize>,
}

fn default_category() -> String {
    "other".into()
}
fn default_priority() -> String {
    "medium".into()
}

#[tauri::command]
pub async fn add_download(
    state: State<'_, AppState>,
    req: CreateDownloadReq,
) -> Result<String, String> {
    let mut source = validate_source(&req.url)?;
    // FTP logins stay in memory: the stored URL never carries them.
    let (clean_url, ftp_creds) = crate::ftp::split_credentials(&source.url);
    source.url = clean_url;
    let name = if req.name.trim().is_empty() {
        crate::meta::name_for_source(&source)
    } else {
        sanitize_filename(&req.name)
    };
    let priority = db_priority(&req.priority);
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
            url: &source.url,
            total_size: req.size,
            category: if category.is_empty() {
                "other"
            } else {
                &category
            },
            priority,
            connections_count: state.manager.connections_for(req.connections_count),
        })
        .map_err(|e| e.to_string())?;
    state
        .db
        .set_kind(&id, source.kind)
        .map_err(|e| e.to_string())?;
    if let Some(c) = ftp_creds {
        crate::ftp::register_credentials(&id, c);
    }

    if let Err(e) = state.manager.start(&id) {
        // Do not leave an orphaned row behind if the task could not be started.
        state.db.delete_download(&id).ok();
        return Err(e);
    }
    Ok(id)
}

/// Add a local `.torrent` file chosen in the file dialog.
#[tauri::command]
pub async fn add_torrent_file(state: State<'_, AppState>, path: String) -> Result<String, String> {
    crate::torrent::add_local_torrent(&state.db, &state.manager, std::path::Path::new(&path))
}

#[tauri::command]
pub async fn pause_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.manager.pause(&id).await
}

#[tauri::command]
pub async fn resume_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.manager.resume(&id)
}

#[tauri::command]
pub async fn delete_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.manager.delete(&id).await
}

/// The user pressed Start in the confirmation dialog: the download carries on.
#[tauri::command]
pub async fn confirm_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.manager.confirm(&id);
    Ok(())
}

/// The user pressed Cancel in the confirmation dialog: stop it and delete what it wrote.
#[tauri::command]
pub async fn discard_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.manager.discard(&id).await
}

#[tauri::command]
pub async fn get_state(state: State<'_, AppState>) -> Result<StateDto, String> {
    let rows = state.db.get_all_downloads().map_err(|e| e.to_string())?;
    let segs = state.db.get_all_segments().map_err(|e| e.to_string())?;
    let downloads = {
        let t = state.speeds.lock().unwrap_or_else(|e| e.into_inner());
        let mut dtos = build_dtos(rows, &segs, &t);
        for d in &mut dtos {
            d.awaiting_confirm = state.manager.is_awaiting_confirmation(&d.id);
        }
        dtos
    };
    let settings = state.manager.settings();
    let logs = state.db.get_recent_logs(50).map_err(|e| e.to_string())?;
    Ok(StateDto {
        downloads,
        settings,
        logs,
    })
}

#[tauri::command]
pub async fn save_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    settings.validate()?;
    state
        .db
        .save_app_settings(&settings)
        .map_err(|e| e.to_string())?;
    state.manager.apply_settings(&settings);
    Ok(settings)
}

#[tauri::command]
pub async fn fetch_meta(url: String) -> Result<Meta, String> {
    meta::fetch_meta(&url).await
}

#[tauri::command]
pub async fn clear_completed(state: State<'_, AppState>) -> Result<usize, String> {
    state.db.clear_completed().map_err(|e| e.to_string())
}

/// The AI organizer used to live in the demo Express server. Until an in-app, user-supplied
/// key flow exists (roadmap 0.2) we say so plainly instead of failing obscurely.
#[tauri::command]
pub async fn ai_organize(_prompt: String) -> Result<String, String> {
    Err("The AI Organizer is not configured yet: it needs a Gemini API key supplied in Settings, which is not implemented.".into())
}

/// Token the browser extension must send as `Authorization: Bearer <token>`.
#[tauri::command]
pub async fn get_rpc_token(state: State<'_, AppState>) -> Result<String, String> {
    Ok(state.rpc_token.as_ref().clone())
}

/// Real daemon state for the Browser Integration tab.
#[tauri::command]
pub async fn daemon_status(
    state: State<'_, AppState>,
) -> Result<crate::rpc_daemon::DaemonStatusSnapshot, String> {
    Ok(state.daemon.snapshot(crate::rpc_daemon::RPC_PORT))
}

/// Open a finished file with the OS default application.
#[tauri::command]
pub async fn open_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let path = state.manager.finished_file(&id)?;
    open_with_os(&path)
}

/// Open the folder that contains a finished file.
#[tauri::command]
pub async fn reveal_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let path = state.manager.finished_file(&id)?;
    let dir = path.parent().ok_or("the file has no parent folder")?;
    open_with_os(dir)
}

/// Restart a failed download.
#[tauri::command]
pub async fn retry_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.manager.retry(&id)
}

/// The most recent log lines, newest first (`limit` is capped at 1000).
#[tauri::command]
pub async fn get_logs(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<String>, String> {
    state
        .db
        .get_recent_logs(limit.unwrap_or(100).clamp(1, 1000))
        .map_err(|e| e.to_string())
}

/// Launch the platform opener with the path as a single argument. No shell is involved, and
/// callers only pass canonical absolute paths, so the path cannot be read as an option.
fn open_with_os(path: &std::path::Path) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    let mut child = Command::new(program)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not run {program}: {e}"))?;
    // Reap the child in the background so it does not linger as a zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
