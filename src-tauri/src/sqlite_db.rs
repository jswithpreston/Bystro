// SQLite Persistent Database Driver for Bystro Engine
// Manages tables for downloads, segment workers, preferences, and JSON-RPC queries.

use rusqlite::{params, Connection, Result as SqlResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::segment_allocator::SegmentRange;

#[derive(Debug, Serialize, Deserialize)]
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
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn init(db_path: &str) -> SqlResult<Self> {
        let conn = Connection::open(db_path)?;

        // Execute table migrations
        conn.execute(
            "CREATE TABLE IF NOT EXISTS downloads (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                url TEXT NOT NULL,
                total_size INTEGER NOT NULL,
                downloaded_bytes INTEGER DEFAULT 0,
                status TEXT DEFAULT 'idle',
                priority TEXT DEFAULT 'medium',
                category TEXT DEFAULT 'other',
                connections_count INTEGER DEFAULT 16,
                created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
                completed_at DATETIME
            )",
            [],
        )?;

        conn.execute(
            "CREATE TABLE IF NOT EXISTS segments (
                download_id TEXT,
                segment_id INTEGER,
                start_byte INTEGER NOT NULL,
                end_byte INTEGER NOT NULL,
                downloaded INTEGER DEFAULT 0,
                PRIMARY KEY (download_id, segment_id),
                FOREIGN KEY (download_id) REFERENCES downloads(id) ON DELETE CASCADE
            )",
            [],
        )?;

        conn.execute(
            "CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            )",
            [],
        )?;

        conn.execute(
            "CREATE TABLE IF NOT EXISTS logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                message TEXT NOT NULL,
                timestamp DATETIME DEFAULT CURRENT_TIMESTAMP
            )",
            [],
        )?;

        Ok(Database { conn })
    }

    pub fn insert_download(
        &mut self,
        id: &str,
        name: &str,
        url: &str,
        size: u64,
        category: &str,
        priority: &str,
        connections_count: usize,
    ) -> SqlResult<()> {
        self.conn.execute(
            "INSERT INTO downloads (id, name, url, total_size, category, priority, connections_count) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, name, url, size, category, priority, connections_count],
        )?;
        Ok(())
    }

    pub fn insert_segments(&mut self, download_id: &str, segments: &[SegmentRange]) -> SqlResult<()> {
        let tx = self.conn.transaction()?;
        for seg in segments {
            tx.execute(
                "INSERT OR REPLACE INTO segments (download_id, segment_id, start_byte, end_byte, downloaded) VALUES (?1, ?2, ?3, ?4, 0)",
                params![download_id, seg.id, seg.start_byte, seg.end_byte],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn update_segment_progress(&mut self, download_id: &str, segment_id: usize, downloaded: u64) -> SqlResult<()> {
        self.conn.execute(
            "UPDATE segments SET downloaded = ?1 WHERE download_id = ?2 AND segment_id = ?3",
            params![downloaded, download_id, segment_id],
        )?;

        // Recalculate total downloaded bytes
        self.conn.execute(
            "UPDATE downloads SET downloaded_bytes = (SELECT SUM(downloaded) FROM segments WHERE download_id = ?1) WHERE id = ?1",
            params![download_id],
        )?;
        Ok(())
    }

    pub fn update_status(&mut self, id: &str, status: &str) -> SqlResult<()> {
        if status == "completed" {
            self.conn.execute(
                "UPDATE downloads SET status = ?1, completed_at = CURRENT_TIMESTAMP WHERE id = ?2",
                params![status, id],
            )?;
        } else {
            self.conn.execute(
                "UPDATE downloads SET status = ?1 WHERE id = ?2",
                params![status, id],
            )?;
        }
        Ok(())
    }

    pub fn delete_download(&mut self, id: &str) -> SqlResult<()> {
        self.conn.execute("DELETE FROM segments WHERE download_id = ?1", params![id])?;
        self.conn.execute("DELETE FROM downloads WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn get_all_downloads(&self) -> SqlResult<Vec<Value>> {
        let mut stmt = self.conn.prepare("SELECT id, name, url, total_size, downloaded_bytes, status, priority, category, connections_count, created_at, completed_at FROM downloads ORDER BY created_at DESC")?;
        let rows = stmt.query_map([], |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "url": row.get::<_, String>(2)?,
                "size": row.get::<_, u64>(3)?,
                "downloaded": row.get::<_, u64>(4)?,
                "status": row.get::<_, String>(5)?,
                "priority": row.get::<_, String>(6)?,
                "category": row.get::<_, String>(7)?,
                "connectionsCount": row.get::<_, usize>(8)?,
                "createdAt": row.get::<_, String>(9)?,
                "completedAt": row.get::<_, Option<String>>(10)?,
            }))
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn get_settings(&self) -> SqlResult<Value> {
        Ok(json!({
            "maxConnections": 16,
            "globalSpeedLimit": 0,
            "theme": "dark",
            "clipboardMonitoring": true,
            "tcpOptimization": true,
            "saveDirectory": "/home/user/Downloads/Bystro"
        }))
    }

    pub fn save_settings(&mut self, settings: &Value) -> SqlResult<()> {
        self.conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('app_config', ?1)", params![settings.to_string()])?;
        Ok(())
    }

    pub fn log(&mut self, message: &str) -> SqlResult<()> {
        self.conn.execute("INSERT INTO logs (message) VALUES (?1)", params![message])?;
        Ok(())
    }

    pub fn get_recent_logs(&self, limit: usize) -> SqlResult<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT message FROM logs ORDER BY id DESC LIMIT ?1")?;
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

        let mut stmt = self.conn.prepare(sql)?;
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
