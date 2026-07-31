// SQLite Persistent Database Driver for Bystro Engine
// Manages tables for downloads, segment workers, preferences, and JSON-RPC queries.

use rusqlite::{params, Connection, Result as SqlResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::segment_allocator::SegmentRange;
use std::sync::{Arc, Mutex};
use std::path::Path;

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
}

pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn init(db_path: &str) -> SqlResult<Self> {
        let conn = Connection::open(db_path)?;
        let conn = Arc::new(Mutex::new(conn));

        // Run migrations
        let db = Self { conn: conn.clone() };
        db.run_migrations()?;

        Ok(Self { conn })
    }

    fn run_migrations(&self) -> SqlResult<()> {
        let mut conn = self.conn.lock().unwrap();

        // Create schema_version table if not exists
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_version (
                version INTEGER PRIMARY KEY,
                applied_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            INSERT OR IGNORE INTO schema_version (version) VALUES (0);

            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;"
        )?;

        // Get current version
        let current_version: i32 = conn.query_row(
            "SELECT MAX(version) FROM schema_version",
            [],
            |row| row.get(0),
        )?;

        // Apply migrations
        let migrations_dir = Path::new("src-tauri/migrations");
        if migrations_dir.exists() {
            let mut entries: Vec<_> = std::fs::read_dir(migrations_dir)?
                .filter_map(|e| e.ok())
                .collect();
            entries.sort_by_key(|e| e.file_name());

            for entry in entries {
                let filename = entry.file_name().to_string_lossy().to_string();
                if let Some(version_str) = filename.strip_suffix(".sql") {
                    if let Ok(version) = version_str.parse::<i32>() {
                        if version > current_version {
                            let sql = std::fs::read_to_string(entry.path())?;
                            conn.execute_batch(&sql)?;
                            conn.execute(
                                "INSERT INTO schema_version (version) VALUES (?1)",
                                params![version],
                            )?;
                            tracing::info!("Applied migration v{}", version);
                        }
                    }
                }
            }
        }

        Ok(())
    }

    pub fn insert_download(
        &self,
        id: &str,
        name: &str,
        url: &str,
        total_size: u64,
        category: &str,
        priority: &str,
        connections_count: usize,
    ) -> SqlResult<()> {
        let now = chrono::Utc::now().to_rfc3339();
        self.conn.lock().unwrap().execute(
            "INSERT INTO downloads (id, name, url, total_size, downloaded_bytes, status, priority, category, connections_count, created_at)
             VALUES (?1, ?2, ?3, ?4, 0, 'idle', ?5, ?6, ?7, ?8)",
            params![id, name, url, total_size, priority, category, connections_count, now],
        )?;
        Ok(())
    }

    pub fn update_status(&self, id: &str, status: &str) -> SqlResult<()> {
        let completed_at = if status == "completed" {
            Some(chrono::Utc::now().to_rfc3339())
        } else {
            None
        };
        self.conn.lock().unwrap().execute(
            "UPDATE downloads SET status = ?1, completed_at = ?2 WHERE id = ?3",
            params![status, completed_at, id],
        )?;
        Ok(())
    }

    pub fn insert_segments(&self, download_id: &str, segments: &[SegmentRange]) -> SqlResult<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        for seg in segments {
            tx.execute(
                "INSERT INTO segments (download_id, segment_id, start_byte, end_byte, downloaded, status)
                 VALUES (?1, ?2, ?3, ?4, 0, 'idle')",
                params![download_id, seg.id, seg.start_byte, seg.end_byte],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn update_segment_progress(&self, download_id: &str, segment_id: usize, downloaded: u64) -> SqlResult<()> {
        self.conn.lock().unwrap().execute(
            "UPDATE segments SET downloaded = ?1 WHERE download_id = ?2 AND segment_id = ?3",
            params![downloaded, download_id, segment_id],
        )?;

        // Update total downloaded bytes
        let total_downloaded: u64 = self.conn.lock().unwrap().query_row(
            "SELECT COALESCE(SUM(downloaded), 0) FROM segments WHERE download_id = ?1",
            params![download_id],
            |row| row.get(0),
        )?;
        self.conn.lock().unwrap().execute(
            "UPDATE downloads SET downloaded_bytes = ?1 WHERE id = ?2",
            params![total_downloaded, download_id],
        )?;
        Ok(())
    }

    pub fn get_all_downloads(&self) -> SqlResult<Vec<DbDownloadItem>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, url, total_size, downloaded_bytes, status, priority, category, connections_count, created_at, completed_at, etag, last_modified, checksum, checksum_type
             FROM downloads ORDER BY created_at DESC"
        )?;
        let rows = stmt.query_map([], |row| {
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
            })
        })?;
        let mut results = Vec::new();
        for r in rows {
            results.push(r?);
        }
        Ok(results)
    }

    pub fn get_download(&self, id: &str) -> SqlResult<Option<DbDownloadItem>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, url, total_size, downloaded_bytes, status, priority, category, connections_count, created_at, completed_at, etag, last_modified, checksum, checksum_type
             FROM downloads WHERE id = ?1"
        )?;
        let mut rows = stmt.query_map(params![id], |row| {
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
            })
        })?;
        if let Some(row) = rows.next() {
            Ok(Some(row?))
        } else {
            Ok(None)
        }
    }

    pub fn update_download_metadata(&self, id: &str, etag: Option<&str>, last_modified: Option<&str>) -> SqlResult<()> {
        self.conn.lock().unwrap().execute(
            "UPDATE downloads SET etag = ?1, last_modified = ?2 WHERE id = ?3",
            params![etag, last_modified, id],
        )?;
        Ok(())
    }

    pub fn update_download_checksum(&self, id: &str, checksum: &str, checksum_type: &str) -> SqlResult<()> {
        self.conn.lock().unwrap().execute(
            "UPDATE downloads SET checksum = ?1, checksum_type = ?2 WHERE id = ?3",
            params![checksum, checksum_type, id],
        )?;
        Ok(())
    }

    pub fn delete_download(&self, id: &str) -> SqlResult<()> {
        self.conn.lock().unwrap().execute("DELETE FROM downloads WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn get_settings(&self) -> SqlResult<Value> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map = serde_json::Map::new();
        for r in rows {
            let (k, v) = r?;
            map.insert(k, json!(v));
        }
        Ok(Value::Object(map))
    }

    pub fn save_settings(&self, settings: &Value) -> SqlResult<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        if let Value::Object(map) = settings {
            for (k, v) in map {
                let val_str = v.to_string();
                tx.execute(
                    "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                    params![k, val_str],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn log(&self, message: &str) -> SqlResult<()> {
        let conn = self.conn.lock().unwrap();
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO logs (message, created_at) VALUES (?1, ?2)",
            params![message, now],
        )?;
        Ok(())
    }

    pub fn get_recent_logs(&self, limit: usize) -> SqlResult<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT message FROM logs ORDER BY id DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit], |row| row.get(0))?;
        let mut logs = Vec::new();
        for r in rows {
            logs.push(r?);
        }
        Ok(logs)
    }

    pub fn execute_raw_query(&self, sql: &str) -> SqlResult<Vec<Value>> {
        // Only allow SELECT statements for safety
        let trimmed = sql.trim().to_uppercase();
        if !trimmed.starts_with("SELECT") && !trimmed.starts_with("WITH") {
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR),
                Some("Only SELECT queries are allowed".to_string())
            ));
        }

        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(sql)?;
        let column_count = stmt.column_count();
        let column_names: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();

        let rows = stmt.query_map([], |row| {
            let mut map = serde_json::Map::new();
            for i in 0..column_count {
                let col = &column_names[i];
                let val: Value = match row.get_ref(i) {
                    Ok(rusqlite::types::ValueRef::Null) => Value::Null,
                    Ok(rusqlite::types::ValueRef::Integer(n)) => json!(n),
                    Ok(rusqlite::types::ValueRef::Real(f)) => json!(f),
                    Ok(rusqlite::types::ValueRef::Text(s)) => json!(String::from_utf8_lossy(s)),
                    Ok(rusqlite::types::ValueRef::Blob(b)) => json!(format!("<blob {} bytes>", b.len())),
                    Err(_) => Value::Null,
                };
                map.insert(col.clone(), val);
            }
            Ok(Value::Object(map))
        })?;

        let mut results = Vec::new();
        for r in rows {
            results.push(r?);
        }
        Ok(results)
    }
}