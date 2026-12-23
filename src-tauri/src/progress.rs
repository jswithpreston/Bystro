// Pushes live download state to the UI as `download://progress` events.

use crate::dto::{build_dtos, sample_speeds, SpeedTracker};
use crate::sqlite_db::Database;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::Emitter;

pub const PROGRESS_EVENT: &str = "download://progress";
const TICK: Duration = Duration::from_millis(500);

pub type SharedTracker = Arc<Mutex<SpeedTracker>>;

/// Emit a snapshot every tick while anything is downloading, plus one final snapshot
/// after activity stops so the UI sees the terminal status.
pub async fn run_emitter(app: tauri::AppHandle, db: Database, tracker: SharedTracker) {
    let mut interval = tokio::time::interval(TICK);
    let mut was_active = false;
    loop {
        interval.tick().await;
        let Ok(rows) = db.get_all_downloads() else {
            continue;
        };
        let active = rows
            .iter()
            .any(|r| matches!(r.status.as_str(), "queued" | "downloading"));
        if !active && !was_active {
            continue;
        }
        was_active = active;
        let segs = db.get_all_segments().unwrap_or_default();
        let dtos = {
            let mut t = tracker.lock().unwrap_or_else(|e| e.into_inner());
            sample_speeds(&mut t, &rows, &segs, Instant::now());
            build_dtos(rows, &segs, &t)
        };
        if let Err(e) = app.emit(PROGRESS_EVENT, &dtos) {
            tracing::debug!("progress emit failed: {e}");
        }
    }
}
