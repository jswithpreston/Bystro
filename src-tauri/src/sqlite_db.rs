// SQLite persistence for Bystro.
//
// `Database` is a cheap-to-clone handle around a single connection. Every public method takes
// the connection lock exactly once, and multi-statement updates run in one transaction.

use crate::dto::AppSettings;
use crate::segment_allocator::SegmentRange;
use rusqlite::{params, Connection, Result as SqlResult, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// Migrations are embedded at compile time so installed packages can create the schema.
const MIGRATIONS: &[(i32, &str)] = &[
    (1, include_str!("../migrations/001_initial.sql")),
    (2, include_str!("../migrations/002_download_state.sql")),
    (
        3,
        include_str!("../migrations/003_constraints_and_checksum.sql"),
    ),
    (4, include_str!("../migrations/004_kind.sql")),
];

const MAX_LOG_ROWS: i64 = 500;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DbDownloadItem {
    pub id: String,
    pub name: String,
    pub url: String,
    pub total_size: u64,
    pub downloaded_bytes: u64,
    pub status: String,
    pub priority: String,
    pub category: String,
    pub connections_count: usize,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub checksum: Option<String>,
    pub checksum_type: Option<String>,
    pub error: Option<String>,
    pub final_path: Option<String>,
    pub accept_ranges: bool,
    /// Backend that runs it: "http", "ftp", "magnet", "torrent" or "external" (see `kind.rs`).
    pub kind: String,
}

#[derive(Debug, Clone)]
pub struct DbSegment {
    pub segment_id: usize,
    pub start_byte: u64,
    pub end_byte: u64,
    pub downloaded: u64,
    pub status: String,
}

pub struct NewDownload<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub url: &'a str,
    pub total_size: u64,
    pub category: &'a str,
    pub priority: &'a str,
    pub connections_count: usize,
}

const DOWNLOAD_COLS: &str =
    "id, name, url, total_size, downloaded_bytes, status, priority, category, \
     connections_count, created_at, completed_at, etag, last_modified, checksum, checksum_type, \
     error, final_path, accept_ranges, kind";

fn row_to_download(row: &Row<'_>) -> SqlResult<DbDownloadItem> {
    Ok(DbDownloadItem {
        id: row.get(0)?,
        name: row.get(1)?,
        url: row.get(2)?,
        total_size: row.get(3)?,
        downloaded_bytes: row.get(4)?,
        status: row.get(5)?,
        priority: row.get(6)?,
        category: row.get(7)?,
        connections_count: row.get(8)?,
        created_at: row.get(9)?,
        completed_at: row.get(10)?,
        etag: row.get(11)?,
        last_modified: row.get(12)?,
        checksum: row.get(13)?,
        checksum_type: row.get(14)?,
        error: row.get(15)?,
        final_path: row.get(16)?,
        accept_ranges: row.get::<_, i64>(17)? != 0,
        kind: row.get(18)?,
    })
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn init(db_path: &str) -> SqlResult<Self> {
        let conn = Connection::open(db_path)?;
        // Connection-level pragmas (no-ops inside a transaction, so set them here).
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // WAL makes NORMAL durable enough (a crash can lose the last progress ticks only), and
        // the busy timeout keeps a second handle from failing instantly on a short lock.
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.run_migrations()?;
        Ok(db)
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        // A panic in another thread must not permanently brick the database handle.
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run_migrations(&self) -> SqlResult<()> {
        let mut conn = self.conn();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_version (
                version INTEGER PRIMARY KEY,
                applied_at TEXT NOT NULL DEFAULT (datetime('now'))
            );",
        )?;
        let current: i32 = conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_version",
            [],
            |r| r.get(0),
        )?;
        for (version, sql) in MIGRATIONS {
            if *version > current {
                let tx = conn.transaction()?;
                tx.execute_batch(sql)?;
                tx.execute(
                    "INSERT INTO schema_version (version) VALUES (?1)",
                    params![version],
                )?;
                tx.commit()?;
                tracing::info!("Applied migration v{}", version);
            }
        }
        Ok(())
    }

    pub fn insert_download(&self, d: &NewDownload<'_>) -> SqlResult<()> {
        let now = chrono::Utc::now().to_rfc3339();
        self.conn().execute(
            "INSERT INTO downloads (id, name, url, total_size, downloaded_bytes, status, priority, category, connections_count, created_at)
             VALUES (?1, ?2, ?3, ?4, 0, 'queued', ?5, ?6, ?7, ?8)",
            params![d.id, d.name, d.url, d.total_size, d.priority, d.category, d.connections_count, now],
        )?;
        Ok(())
    }

    pub fn update_status(&self, id: &str, status: &str) -> SqlResult<()> {
        let now = chrono::Utc::now().to_rfc3339();
        self.conn().execute(
            "UPDATE downloads SET status = ?1,
                completed_at = CASE WHEN ?1 = 'completed' THEN ?2 ELSE completed_at END,
                error = CASE WHEN ?1 = 'failed' THEN error ELSE NULL END
             WHERE id = ?3",
            params![status, now, id],
        )?;
        Ok(())
    }

    pub fn set_kind(&self, id: &str, kind: crate::kind::Kind) -> SqlResult<()> {
        self.conn().execute(
            "UPDATE downloads SET kind = ?1 WHERE id = ?2",
            params![kind.as_str(), id],
        )?;
        Ok(())
    }

    /// Name a download whose name was not known when it was queued.
    pub fn set_name(&self, id: &str, name: &str) -> SqlResult<()> {
        self.conn().execute(
            "UPDATE downloads SET name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
        Ok(())
    }

    /// Point a download at the direct media file found behind a web page.
    pub fn set_resolved(&self, id: &str, url: &str, name: &str) -> SqlResult<()> {
        self.conn().execute(
            "UPDATE downloads SET url = ?1, name = ?2 WHERE id = ?3",
            params![url, name, id],
        )?;
        Ok(())
    }

    pub fn set_failed(&self, id: &str, message: &str) -> SqlResult<()> {
        self.conn().execute(
            "UPDATE downloads SET status = 'failed', error = ?1 WHERE id = ?2",
            params![message, id],
        )?;
        Ok(())
    }

    pub fn set_completed(&self, id: &str, final_path: &str, checksum: &str) -> SqlResult<()> {
        let now = chrono::Utc::now().to_rfc3339();
        self.conn().execute(
            "UPDATE downloads SET status = 'completed', completed_at = ?1, final_path = ?2,
                checksum = ?3, checksum_type = 'sha256', error = NULL,
                downloaded_bytes = total_size
             WHERE id = ?4",
            params![now, final_path, checksum, id],
        )?;
        Ok(())
    }

    pub fn set_remote_info(
        &self,
        id: &str,
        total_size: u64,
        etag: Option<&str>,
        last_modified: Option<&str>,
        accept_ranges: bool,
    ) -> SqlResult<()> {
        self.conn().execute(
            "UPDATE downloads SET total_size = ?1, etag = ?2, last_modified = ?3, accept_ranges = ?4 WHERE id = ?5",
            params![total_size, etag, last_modified, accept_ranges as i64, id],
        )?;
        Ok(())
    }

    /// Record the hash the finished file must match. `None` clears it. Callers pass a
    /// validated lowercase hex SHA-256 (see `download_engine::normalize_sha256`).
    pub fn set_expected_sha256(&self, id: &str, sha256: Option<&str>) -> SqlResult<()> {
        self.conn().execute(
            "UPDATE downloads SET expected_sha256 = ?1 WHERE id = ?2",
            params![sha256, id],
        )?;
        Ok(())
    }

    /// The hash the finished file must match, if one was recorded. Kept off `DbDownloadItem`
    /// so the shared row type (and its DTO conversions) stay unchanged.
    pub fn get_expected_sha256(&self, id: &str) -> SqlResult<Option<String>> {
        self.conn()
            .query_row(
                "SELECT expected_sha256 FROM downloads WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                e => Err(e),
            })
    }

    /// Progress of a download run by a helper program (no segments). `total` is only
    /// written when known (non-zero), so an estimate never shrinks to 0.
    pub fn update_progress(&self, id: &str, downloaded: u64, total: u64) -> SqlResult<()> {
        self.conn().execute(
            "UPDATE downloads SET downloaded_bytes = ?1,
                total_size = CASE WHEN ?2 > 0 THEN ?2 ELSE total_size END
             WHERE id = ?3 AND (downloaded_bytes != ?1 OR (?2 > 0 AND total_size != ?2))",
            params![downloaded, total, id],
        )?;
        Ok(())
    }

    pub fn set_total_size(&self, id: &str, total_size: u64) -> SqlResult<()> {
        self.conn().execute(
            "UPDATE downloads SET total_size = ?1 WHERE id = ?2",
            params![total_size, id],
        )?;
        Ok(())
    }

    /// Replace the segment map of a download (used on a fresh start) and reset its progress.
    pub fn replace_segments(&self, download_id: &str, segments: &[SegmentRange]) -> SqlResult<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM segments WHERE download_id = ?1",
            params![download_id],
        )?;
        for seg in segments {
            tx.execute(
                "INSERT INTO segments (download_id, segment_id, start_byte, end_byte, downloaded, status)
                 VALUES (?1, ?2, ?3, ?4, 0, 'idle')",
                params![download_id, seg.id, seg.start_byte, seg.end_byte],
            )?;
        }
        tx.execute(
            "UPDATE downloads SET downloaded_bytes = 0 WHERE id = ?1",
            params![download_id],
        )?;
        tx.commit()
    }

    pub fn get_segments(&self, download_id: &str) -> SqlResult<Vec<DbSegment>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT segment_id, start_byte, end_byte, downloaded, status FROM segments
             WHERE download_id = ?1 ORDER BY segment_id",
        )?;
        let rows = stmt.query_map(params![download_id], |r| {
            Ok(DbSegment {
                segment_id: r.get(0)?,
                start_byte: r.get(1)?,
                end_byte: r.get(2)?,
                downloaded: r.get(3)?,
                status: r.get(4)?,
            })
        })?;
        rows.collect()
    }

    pub fn get_all_segments(&self) -> SqlResult<HashMap<String, Vec<DbSegment>>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT download_id, segment_id, start_byte, end_byte, downloaded, status
             FROM segments ORDER BY download_id, segment_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                DbSegment {
                    segment_id: r.get(1)?,
                    start_byte: r.get(2)?,
                    end_byte: r.get(3)?,
                    downloaded: r.get(4)?,
                    status: r.get(5)?,
                },
            ))
        })?;
        let mut map: HashMap<String, Vec<DbSegment>> = HashMap::new();
        for row in rows {
            let (id, seg) = row?;
            map.entry(id).or_default().push(seg);
        }
        Ok(map)
    }

    /// Remove finished downloads from the list (files on disk are left alone).
    pub fn clear_completed(&self) -> SqlResult<usize> {
        self.conn()
            .execute("DELETE FROM downloads WHERE status = 'completed'", [])
    }

    /// Record segment progress and refresh the parent total in a single transaction.
    /// A call that changes nothing writes nothing, and the parent row is only touched when
    /// the recomputed total differs from the stored one.
    pub fn update_segment_progress(
        &self,
        download_id: &str,
        segment_id: usize,
        downloaded: u64,
        status: &str,
    ) -> SqlResult<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE segments SET downloaded = ?1, status = ?2
             WHERE download_id = ?3 AND segment_id = ?4 AND (downloaded != ?1 OR status != ?2)",
            params![downloaded, status, download_id, segment_id],
        )?;
        if changed > 0 {
            tx.execute(
                "UPDATE downloads SET downloaded_bytes = ?2
                 WHERE id = ?1 AND downloaded_bytes != ?2",
                params![
                    download_id,
                    tx.query_row(
                        "SELECT COALESCE(SUM(downloaded), 0) FROM segments WHERE download_id = ?1",
                        params![download_id],
                        |r| r.get::<_, u64>(0),
                    )?
                ],
            )?;
        }
        tx.commit()
    }

    /// Record how many bytes a backend without segments (torrent, FTP, ...) has fetched.
    pub fn update_progress(&self, id: &str, downloaded: u64) -> SqlResult<()> {
        self.conn().execute(
            "UPDATE downloads SET downloaded_bytes = ?1 WHERE id = ?2 AND downloaded_bytes != ?1",
            params![downloaded, id],
        )?;
        Ok(())
    }

    pub fn get_all_downloads(&self) -> SqlResult<Vec<DbDownloadItem>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT {DOWNLOAD_COLS} FROM downloads ORDER BY created_at DESC"
        ))?;
        let rows = stmt.query_map([], row_to_download)?;
        rows.collect()
    }

    /// Downloads waiting for a slot, in start order: high before normal before low,
    /// then oldest first.
    pub fn queued_downloads(&self) -> SqlResult<Vec<DbDownloadItem>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT {DOWNLOAD_COLS} FROM downloads WHERE status = 'queued'
             ORDER BY CASE priority WHEN 'high' THEN 0 WHEN 'low' THEN 2 ELSE 1 END,
                      created_at ASC, rowid ASC"
        ))?;
        let rows = stmt.query_map([], row_to_download)?;
        rows.collect()
    }

    pub fn get_download(&self, id: &str) -> SqlResult<Option<DbDownloadItem>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT {DOWNLOAD_COLS} FROM downloads WHERE id = ?1"
        ))?;
        let mut rows = stmt.query_map(params![id], row_to_download)?;
        rows.next().transpose()
    }

    pub fn delete_download(&self, id: &str) -> SqlResult<()> {
        self.conn()
            .execute("DELETE FROM downloads WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Downloads left as `downloading`/`queued` by a previous run were interrupted.
    pub fn mark_interrupted_as_paused(&self) -> SqlResult<usize> {
        self.conn().execute(
            "UPDATE downloads SET status = 'paused' WHERE status IN ('downloading', 'queued')",
            [],
        )
    }

    /// Typed settings are stored as one JSON document under the key `app`.
    /// Missing or unreadable settings fall back to `defaults`.
    pub fn get_app_settings(&self, defaults: AppSettings) -> AppSettings {
        let raw: Option<String> = self
            .conn()
            .query_row("SELECT value FROM settings WHERE key = 'app'", [], |r| {
                r.get(0)
            })
            .ok();
        match raw {
            Some(s) => AppSettings::from_stored(&s, &defaults),
            None => defaults,
        }
    }

    pub fn save_app_settings(&self, settings: &AppSettings) -> SqlResult<()> {
        let json = serde_json::to_string(settings).expect("settings serialize");
        self.conn().execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('app', ?1)",
            params![json],
        )?;
        Ok(())
    }

    pub fn log(&self, message: &str) -> SqlResult<()> {
        let now = chrono::Utc::now().to_rfc3339();
        let conn = self.conn();
        conn.execute(
            "INSERT INTO logs (message, created_at) VALUES (?1, ?2)",
            params![message, now],
        )?;
        conn.execute(
            "DELETE FROM logs WHERE id <= (SELECT MAX(id) FROM logs) - ?1",
            params![MAX_LOG_ROWS],
        )?;
        Ok(())
    }

    pub fn get_recent_logs(&self, limit: usize) -> SqlResult<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT message FROM logs ORDER BY id DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit], |row| row.get(0))?;
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> (Database, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("bystro-test-{}.db", uuid::Uuid::new_v4()));
        (Database::init(path.to_str().unwrap()).unwrap(), path)
    }

    fn new_dl(id: &str) -> NewDownload<'_> {
        NewDownload {
            id,
            name: "f.bin",
            url: "https://x/f",
            total_size: 10,
            category: "other",
            priority: "normal",
            connections_count: 4,
        }
    }

    #[test]
    fn migrations_apply_on_empty_db_and_are_idempotent() {
        let (db, path) = temp_db();
        drop(db);
        let db = Database::init(path.to_str().unwrap()).expect("second init");
        db.insert_download(&new_dl("a"))
            .expect("downloads table exists");
        let d = db.get_download("a").unwrap().unwrap();
        assert_eq!(d.status, "queued");
        assert!(d.error.is_none());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn segment_progress_updates_parent_total_atomically() {
        let (db, path) = temp_db();
        db.insert_download(&new_dl("a")).unwrap();
        let segs = vec![
            SegmentRange {
                id: 0,
                start_byte: 0,
                end_byte: 4,
            },
            SegmentRange {
                id: 1,
                start_byte: 5,
                end_byte: 9,
            },
        ];
        db.replace_segments("a", &segs).unwrap();
        db.update_segment_progress("a", 0, 5, "completed").unwrap();
        db.update_segment_progress("a", 1, 2, "active").unwrap();
        assert_eq!(db.get_download("a").unwrap().unwrap().downloaded_bytes, 7);
        // replacing segments must not leave duplicates
        db.replace_segments("a", &segs).unwrap();
        assert_eq!(db.get_segments("a").unwrap().len(), 2);
        assert_eq!(db.get_download("a").unwrap().unwrap().downloaded_bytes, 0);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn status_transitions_preserve_completed_at_and_record_errors() {
        let (db, path) = temp_db();
        db.insert_download(&new_dl("a")).unwrap();
        db.set_completed("a", "/tmp/f.bin", "abc").unwrap();
        let done_at = db.get_download("a").unwrap().unwrap().completed_at;
        assert!(done_at.is_some());
        db.update_status("a", "paused").unwrap();
        assert_eq!(db.get_download("a").unwrap().unwrap().completed_at, done_at);
        db.set_failed("a", "boom").unwrap();
        let d = db.get_download("a").unwrap().unwrap();
        assert_eq!(
            (d.status.as_str(), d.error.as_deref()),
            ("failed", Some("boom"))
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn settings_round_trip_and_fall_back_to_defaults() {
        let (db, path) = temp_db();
        let defaults = AppSettings::defaults("/tmp/d".into());
        assert_eq!(db.get_app_settings(defaults.clone()), defaults);
        let custom = AppSettings {
            max_connections: 8,
            global_speed_limit: 1234,
            ..defaults.clone()
        };
        db.save_app_settings(&custom).unwrap();
        assert_eq!(db.get_app_settings(defaults), custom);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn clear_completed_only_removes_completed() {
        let (db, path) = temp_db();
        db.insert_download(&new_dl("a")).unwrap();
        db.insert_download(&new_dl("b")).unwrap();
        db.set_completed("a", "/x", "h").unwrap();
        assert_eq!(db.clear_completed().unwrap(), 1);
        assert!(db.get_download("a").unwrap().is_none());
        assert!(db.get_download("b").unwrap().is_some());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn logs_are_capped() {
        let (db, path) = temp_db();
        for i in 0..(MAX_LOG_ROWS + 50) {
            db.log(&format!("m{i}")).unwrap();
        }
        assert!(db.get_recent_logs(10_000).unwrap().len() as i64 <= MAX_LOG_ROWS + 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn upgrades_a_populated_v2_database_to_v3_keeping_data() {
        let path = std::env::temp_dir().join(format!("bystro-mig-{}.db", uuid::Uuid::new_v4()));
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_version (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL DEFAULT (datetime('now')));",
            )
            .unwrap();
            for (v, sql) in &MIGRATIONS[..2] {
                conn.execute_batch(sql).unwrap();
                conn.execute(
                    "INSERT INTO schema_version (version) VALUES (?1)",
                    params![v],
                )
                .unwrap();
            }
            conn.execute_batch(
                "INSERT INTO downloads (id,name,url,total_size,downloaded_bytes,status,priority,category,created_at,etag,error)
                   VALUES ('a','a.bin','http://x/a',10,7,'paused','high','video','2024-01-01','\"e\"','boom'),
                          ('b','b.bin','http://x/b',5,0,'weird','urgent','','2024-01-02',NULL,NULL);
                 INSERT INTO segments (download_id,segment_id,start_byte,end_byte,downloaded,status)
                   VALUES ('a',0,0,4,5,'completed'),('a',1,5,9,2,'active'),('b',0,0,4,0,'bogus');",
            )
            .unwrap();
        }
        let db = Database::init(path.to_str().unwrap()).unwrap();
        let a = db.get_download("a").unwrap().unwrap();
        assert_eq!(
            (a.status.as_str(), a.priority.as_str(), a.category.as_str()),
            ("paused", "high", "video")
        );
        assert_eq!(
            (a.downloaded_bytes, a.etag.as_deref(), a.error.as_deref()),
            (7, Some("\"e\""), Some("boom"))
        );
        assert!(db.get_expected_sha256("a").unwrap().is_none());
        let b = db.get_download("b").unwrap().unwrap();
        assert_eq!(
            (b.status.as_str(), b.priority.as_str(), b.category.as_str()),
            ("failed", "normal", "other")
        );
        let segs = db.get_segments("a").unwrap();
        assert_eq!(segs.len(), 2);
        assert_eq!((segs[1].downloaded, segs[1].status.as_str()), (2, "active"));
        assert_eq!(db.get_segments("b").unwrap()[0].status, "idle");
        // cascade and indexes still work
        db.delete_download("a").unwrap();
        assert!(db.get_segments("a").unwrap().is_empty());
        let conn = db.conn();
        let idx: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name IN ('idx_segments_download','idx_downloads_status','idx_downloads_created')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx, 3);
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn check_constraints_reject_bad_values() {
        let (db, path) = temp_db();
        db.insert_download(&new_dl("a")).unwrap();
        assert!(db.update_status("a", "exploding").is_err());
        let conn = db.conn();
        assert!(conn
            .execute(
                "UPDATE downloads SET priority = 'urgent' WHERE id = 'a'",
                []
            )
            .is_err());
        assert!(conn
            .execute("UPDATE downloads SET category = '  ' WHERE id = 'a'", [])
            .is_err());
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn unchanged_progress_writes_nothing_and_expected_sha_round_trips() {
        let (db, path) = temp_db();
        db.insert_download(&new_dl("a")).unwrap();
        db.replace_segments(
            "a",
            &[SegmentRange {
                id: 0,
                start_byte: 0,
                end_byte: 9,
            }],
        )
        .unwrap();
        db.update_segment_progress("a", 0, 4, "active").unwrap();
        let before = db.conn().total_changes();
        db.update_segment_progress("a", 0, 4, "active").unwrap();
        assert_eq!(db.conn().total_changes(), before);
        db.set_expected_sha256("a", Some("ab")).unwrap();
        assert_eq!(db.get_expected_sha256("a").unwrap().as_deref(), Some("ab"));
        let _ = std::fs::remove_file(&path);
    }
}
