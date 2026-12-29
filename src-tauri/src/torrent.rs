//! Torrent and magnet downloads. Placeholder: replaced by a real backend (see docs/ARCHITECTURE.md).
//!
//! Contract shared by every backend: `run` returns `Outcome::Completed` when the finished
//! file or folder is in the save directory and the row is marked completed in the database
//! (`Database::set_completed`), `Outcome::Paused` when `cancel` fired, and an error
//! (the manager then marks the row failed with that message) otherwise. Progress is written
//! with `Database::update_progress`-style calls so the UI's progress events pick it up.

use crate::download_engine::{DownloadTask, Outcome};
use crate::sqlite_db::{Database, DbDownloadItem};
use anyhow::{bail, Result};
use tokio_util::sync::CancellationToken;

pub async fn run(
    _task: &DownloadTask,
    _row: &DbDownloadItem,
    _db: &Database,
    _cancel: CancellationToken,
) -> Result<Outcome> {
    bail!("Torrent and magnet downloads are not implemented yet")
}
