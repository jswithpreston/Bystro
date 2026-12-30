// Pushes live download state to the UI as `download://progress` events.

use crate::dto::{build_dtos, sample_speeds, SpeedTracker};
use crate::sqlite_db::Database;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

pub const PROGRESS_EVENT: &str = "download://progress";
const TICK: Duration = Duration::from_millis(500);

pub type SharedTracker = Arc<Mutex<SpeedTracker>>;

/// What the UI would see for each download: if this is unchanged since the last emit and
/// nothing is active, there is nothing new to send.
pub fn fingerprint(
    rows: &[crate::sqlite_db::DbDownloadItem],
) -> Vec<(String, String, u64, String)> {
    rows.iter()
        .map(|r| {
            (
                r.id.clone(),
                r.status.clone(),
                r.downloaded_bytes,
                r.name.clone(),
            )
        })
        .collect()
}

/// Emit a snapshot every tick while anything is downloading, and whenever the visible state
/// changed since the last emit. The second rule matters: a download that is added, finished
/// or failed between two ticks (a small file on a fast link) is never "active" at a tick, and
/// would otherwise never be reported.
pub async fn run_emitter(
    app: tauri::AppHandle,
    db: Database,
    tracker: SharedTracker,
    manager: crate::download_manager::DownloadManager,
) {
    let mut interval = tokio::time::interval(TICK);
    let mut last_sent: Option<Vec<(String, String, u64, String)>> = None;
    loop {
        interval.tick().await;
        if manager.take_fresh_confirmations() {
            raise_window(&app);
        }
        let Ok(rows) = db.get_all_downloads() else {
            continue;
        };
        let active = rows
            .iter()
            .any(|r| matches!(r.status.as_str(), "queued" | "downloading"));
        let awaiting: Vec<String> = rows
            .iter()
            .filter(|r| manager.is_awaiting_confirmation(&r.id))
            .map(|r| r.id.clone())
            .collect();
        let mut print = fingerprint(&rows);
        // A change in who is waiting for the dialog must reach the UI even if nothing else moved.
        print.extend(
            awaiting
                .iter()
                .map(|id| (id.clone(), "awaiting".into(), 0, String::new())),
        );
        if !active && last_sent.as_ref() == Some(&print) {
            continue;
        }
        last_sent = Some(print);
        let segs = db.get_all_segments().unwrap_or_default();
        let dtos = {
            let mut t = tracker.lock().unwrap_or_else(|e| e.into_inner());
            sample_speeds(&mut t, &rows, &segs, Instant::now());
            let mut dtos = build_dtos(rows, &segs, &t);
            for d in &mut dtos {
                d.awaiting_confirm = awaiting.contains(&d.id);
            }
            dtos
        };
        if let Err(e) = app.emit(PROGRESS_EVENT, &dtos) {
            tracing::debug!("progress emit failed: {e}");
        }
    }
}

/// Bring the main window forward so the user sees the confirmation dialog. A compositor may
/// refuse to hand focus to a background app (KDE Wayland does by default); then the taskbar
/// entry is flagged instead, which is the most such a system allows.
fn raise_window(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    window.show().ok();
    window.unminimize().ok();
    if window.set_focus().is_err() {
        window
            .request_user_attention(Some(tauri::UserAttentionType::Informational))
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlite_db::DbDownloadItem;

    fn row(id: &str, status: &str, bytes: u64) -> DbDownloadItem {
        DbDownloadItem {
            id: id.into(),
            name: "f".into(),
            url: "http://x/".into(),
            total_size: 10,
            downloaded_bytes: bytes,
            status: status.into(),
            priority: "normal".into(),
            category: "other".into(),
            connections_count: 1,
            created_at: String::new(),
            completed_at: None,
            etag: None,
            last_modified: None,
            checksum: None,
            checksum_type: None,
            error: None,
            final_path: None,
            accept_ranges: true,
            kind: "http".into(),
        }
    }

    #[test]
    fn fingerprint_changes_when_a_download_finishes_between_ticks() {
        // queued at one tick, completed by the next: never "active" when sampled
        let before = fingerprint(&[row("a", "queued", 0)]);
        let after = fingerprint(&[row("a", "completed", 10)]);
        assert_ne!(before, after);
        assert_eq!(after, fingerprint(&[row("a", "completed", 10)]));
    }
}
