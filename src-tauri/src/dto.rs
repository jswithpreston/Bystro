// Wire types shared with the React UI (camelCase JSON), plus live speed tracking.

use crate::sqlite_db::{DbDownloadItem, DbSegment};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Instant;
use ts_rs::TS;

/// Sentinel the UI treats as "unknown ETA".
pub const ETA_UNKNOWN: u64 = 9999;

#[derive(Debug, Clone, Serialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct SegmentDto {
    pub id: usize,
    #[ts(type = "number")]
    pub start: u64,
    #[ts(type = "number")]
    pub end: u64,
    #[ts(type = "number")]
    pub downloaded: u64,
    pub speed: f64,
    #[ts(type = "\"idle\" | \"connecting\" | \"streaming\" | \"retrying\" | \"completed\"")]
    pub status: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct DownloadDto {
    pub id: String,
    pub name: String,
    pub url: String,
    #[ts(type = "number")]
    pub size: u64,
    #[ts(type = "number")]
    pub downloaded: u64,
    #[ts(type = "\"idle\" | \"downloading\" | \"paused\" | \"completed\" | \"failed\"")]
    pub status: String,
    pub speed: f64,
    #[ts(type = "number")]
    pub eta: u64,
    #[ts(type = "\"videos\" | \"documents\" | \"applications\" | \"archives\" | \"other\"")]
    pub category: String,
    #[ts(type = "\"high\" | \"medium\" | \"low\"")]
    pub priority: String,
    pub connections_count: usize,
    pub segments: Vec<SegmentDto>,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub error: Option<String>,
    pub final_path: Option<String>,
    #[ts(type = "\"http\" | \"ftp\" | \"magnet\" | \"torrent\" | \"external\"")]
    pub kind: String,
    /// The browser extension handed this download over and the user has not yet pressed Start
    /// or Cancel in the confirmation dialog. It is already downloading.
    pub awaiting_confirm: bool,
}

/// Everything `get_state` returns to the UI.
#[derive(Debug, Clone, Serialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct StateDto {
    pub downloads: Vec<DownloadDto>,
    pub settings: AppSettings,
    pub logs: Vec<String>,
}

/// Upper bound for `globalSpeedLimit` (bytes/second): 10 GiB/s.
pub const MAX_SPEED_LIMIT: u64 = 10 * 1024 * 1024 * 1024;
const MAX_PATH_LEN: usize = 4096;

/// Each field has its own default so a payload (or stored row) missing one field is still
/// usable; `from_stored` additionally drops a field that is present but invalid.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_max_connections")]
    pub max_connections: usize,
    /// Bytes per second; 0 = unlimited.
    #[serde(default)]
    #[ts(type = "number")]
    pub global_speed_limit: u64,
    /// How many downloads may run at once; the rest wait in the queue.
    #[serde(default = "default_max_simultaneous")]
    pub max_simultaneous_downloads: usize,
    /// Only the dark theme is implemented (roadmap 4.16).
    #[serde(default = "default_theme")]
    #[ts(type = "\"dark\"")]
    pub theme: String,
    #[serde(default)]
    pub save_directory: String,
}

pub const MAX_SIMULTANEOUS_LIMIT: usize = 16;

fn default_max_simultaneous() -> usize {
    3
}
fn default_max_connections() -> usize {
    16
}
fn default_theme() -> String {
    "dark".into()
}

impl AppSettings {
    pub fn defaults(save_directory: String) -> Self {
        Self {
            max_connections: default_max_connections(),
            global_speed_limit: 0,
            max_simultaneous_downloads: default_max_simultaneous(),
            theme: default_theme(),
            save_directory,
        }
    }

    /// Parse stored settings field by field: a field that is missing, has the wrong type
    /// or is out of range falls back to its default, the others are kept.
    pub fn from_stored(raw: &str, defaults: &AppSettings) -> AppSettings {
        let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw)
        else {
            return defaults.clone();
        };
        fn get<T: serde::de::DeserializeOwned>(
            map: &serde_json::Map<String, serde_json::Value>,
            key: &str,
        ) -> Option<T> {
            map.get(key)
                .and_then(|v| serde_json::from_value(v.clone()).ok())
        }
        let mut s = defaults.clone();
        if let Some(v) = get::<usize>(&map, "maxConnections")
            .filter(|v| (1..=crate::segment_allocator::MAX_CONNECTIONS).contains(v))
        {
            s.max_connections = v;
        }
        if let Some(v) = get::<u64>(&map, "globalSpeedLimit").filter(|v| *v <= MAX_SPEED_LIMIT) {
            s.global_speed_limit = v;
        }
        if let Some(v) = get::<usize>(&map, "maxSimultaneousDownloads")
            .filter(|v| (1..=MAX_SIMULTANEOUS_LIMIT).contains(v))
        {
            s.max_simultaneous_downloads = v;
        }
        // theme: only "dark" exists, so whatever was stored, the result is "dark".
        if let Some(v) = get::<String>(&map, "saveDirectory")
            .filter(|v| v.len() <= MAX_PATH_LEN && std::path::Path::new(v).is_absolute())
        {
            s.save_directory = v;
        }
        s
    }

    /// Check every field. Creates `saveDirectory` if it does not exist yet and proves it is
    /// writable, so a bad folder is reported when saving rather than when a download fails.
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=crate::segment_allocator::MAX_CONNECTIONS).contains(&self.max_connections) {
            return Err(format!(
                "maxConnections must be between 1 and {}",
                crate::segment_allocator::MAX_CONNECTIONS
            ));
        }
        if !(1..=MAX_SIMULTANEOUS_LIMIT).contains(&self.max_simultaneous_downloads) {
            return Err(format!(
                "maxSimultaneousDownloads must be between 1 and {MAX_SIMULTANEOUS_LIMIT}"
            ));
        }
        if self.global_speed_limit > MAX_SPEED_LIMIT {
            return Err(format!(
                "globalSpeedLimit must be at most {MAX_SPEED_LIMIT} bytes per second (0 = unlimited)"
            ));
        }
        if self.theme != "dark" {
            return Err("theme must be \"dark\"".into());
        }
        let dir = std::path::Path::new(&self.save_directory);
        if self.save_directory.len() > MAX_PATH_LEN || !dir.is_absolute() {
            return Err("saveDirectory must be an absolute path".into());
        }
        if !dir.is_dir() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("saveDirectory cannot be created: {e}"))?;
        }
        let probe = dir.join(format!(".bystro-write-test-{}", std::process::id()));
        std::fs::File::create(&probe)
            .and_then(|_| std::fs::remove_file(&probe))
            .map_err(|e| format!("saveDirectory is not writable: {e}"))?;
        Ok(())
    }
}

/// UI statuses: idle | downloading | paused | completed | failed.
pub fn ui_status(db: &str) -> &'static str {
    match db {
        "queued" | "downloading" => "downloading",
        "paused" => "paused",
        "completed" => "completed",
        "failed" => "failed",
        _ => "idle",
    }
}

pub fn ui_priority(db: &str) -> &'static str {
    match db {
        "high" => "high",
        "low" => "low",
        _ => "medium",
    }
}

pub fn db_priority(ui: &str) -> &'static str {
    match ui {
        "high" => "high",
        "low" => "low",
        _ => "normal",
    }
}

pub fn ui_category(db: &str) -> &'static str {
    match db {
        "videos" => "videos",
        "documents" => "documents",
        "applications" => "applications",
        "archives" => "archives",
        _ => "other",
    }
}

fn ui_segment_status(db: &str, download_active: bool) -> &'static str {
    match db {
        "completed" => "completed",
        "active" if download_active => "streaming",
        _ => "idle",
    }
}

/// Exponentially-smoothed bytes/second per key, sampled from persisted byte counters.
#[derive(Default)]
pub struct SpeedTracker {
    last: HashMap<String, (u64, Instant, f64)>,
}

impl SpeedTracker {
    pub fn sample(&mut self, key: &str, bytes: u64, now: Instant) -> f64 {
        match self.last.get(key).copied() {
            Some((prev_bytes, prev_t, prev_speed)) => {
                let dt = now.duration_since(prev_t).as_secs_f64();
                if dt < 0.05 {
                    return prev_speed;
                }
                let inst = bytes.saturating_sub(prev_bytes) as f64 / dt;
                let speed = if prev_speed > 0.0 {
                    0.5 * prev_speed + 0.5 * inst
                } else {
                    inst
                };
                self.last.insert(key.to_string(), (bytes, now, speed));
                speed
            }
            None => {
                self.last.insert(key.to_string(), (bytes, now, 0.0));
                0.0
            }
        }
    }

    pub fn speed(&self, key: &str) -> f64 {
        self.last.get(key).map(|v| v.2).unwrap_or(0.0)
    }

    pub fn forget(&mut self, key: &str) {
        self.last.remove(key);
    }
}

fn seg_key(id: &str, seg: usize) -> String {
    format!("{id}#{seg}")
}

/// Sample every active download (updates the tracker).
pub fn sample_speeds(
    tracker: &mut SpeedTracker,
    rows: &[DbDownloadItem],
    segs: &HashMap<String, Vec<DbSegment>>,
    now: Instant,
) {
    for r in rows {
        if ui_status(&r.status) == "downloading" {
            tracker.sample(&r.id, r.downloaded_bytes, now);
            for s in segs.get(&r.id).into_iter().flatten() {
                tracker.sample(&seg_key(&r.id, s.segment_id), s.downloaded, now);
            }
        } else {
            tracker.forget(&r.id);
            for s in segs.get(&r.id).into_iter().flatten() {
                tracker.forget(&seg_key(&r.id, s.segment_id));
            }
        }
    }
}

/// Build UI rows from persisted state and the tracker's latest speeds (read-only).
pub fn build_dtos(
    rows: Vec<DbDownloadItem>,
    segs: &HashMap<String, Vec<DbSegment>>,
    tracker: &SpeedTracker,
) -> Vec<DownloadDto> {
    rows.into_iter()
        .map(|r| {
            let status = ui_status(&r.status);
            let active = status == "downloading";
            let speed = if active { tracker.speed(&r.id) } else { 0.0 };
            let remaining = r.total_size.saturating_sub(r.downloaded_bytes);
            let eta = if active && speed > 1.0 && r.total_size > 0 {
                (remaining as f64 / speed).ceil() as u64
            } else {
                ETA_UNKNOWN
            };
            let segments = segs
                .get(&r.id)
                .into_iter()
                .flatten()
                .map(|s| SegmentDto {
                    id: s.segment_id,
                    start: s.start_byte,
                    end: s.end_byte,
                    downloaded: s.downloaded,
                    speed: if active {
                        tracker.speed(&seg_key(&r.id, s.segment_id))
                    } else {
                        0.0
                    },
                    status: ui_segment_status(&s.status, active).to_string(),
                })
                .collect();
            DownloadDto {
                id: r.id,
                name: if r.name.trim().is_empty() {
                    "Resolving name...".to_string()
                } else {
                    r.name
                },
                url: r.url,
                size: r.total_size,
                downloaded: r.downloaded_bytes,
                status: status.to_string(),
                speed,
                eta,
                category: ui_category(&r.category).to_string(),
                priority: ui_priority(&r.priority).to_string(),
                connections_count: r.connections_count,
                segments,
                created_at: r.created_at,
                completed_at: r.completed_at,
                error: r.error,
                final_path: r.final_path,
                kind: r.kind,
                awaiting_confirm: false, // set by the caller, which owns the manager
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn row(status: &str, total: u64, done: u64) -> DbDownloadItem {
        DbDownloadItem {
            id: "a".into(),
            name: "f".into(),
            url: "http://x/f".into(),
            total_size: total,
            downloaded_bytes: done,
            status: status.into(),
            priority: "normal".into(),
            category: "web_intercept".into(),
            connections_count: 4,
            created_at: "t".into(),
            completed_at: None,
            etag: None,
            last_modified: None,
            checksum: None,
            checksum_type: None,
            error: None,
            final_path: None,
            accept_ranges: true,
            kind: "http".into(),
            awaiting_confirm: false,
        }
    }

    fn seg(downloaded: u64, status: &str) -> DbSegment {
        DbSegment {
            segment_id: 0,
            start_byte: 0,
            end_byte: 999,
            downloaded,
            status: status.into(),
        }
    }

    #[test]
    fn status_priority_category_mapping() {
        assert_eq!(ui_status("queued"), "downloading");
        assert_eq!(ui_status("weird"), "idle");
        assert_eq!(ui_priority("normal"), "medium");
        assert_eq!(db_priority("medium"), "normal");
        assert_eq!(db_priority("garbage"), "normal");
        assert_eq!(ui_category("web_intercept"), "other");
    }

    #[test]
    fn speed_and_eta_come_from_byte_deltas() {
        let mut t = SpeedTracker::default();
        let t0 = Instant::now();
        let mut segs = HashMap::new();
        segs.insert("a".to_string(), vec![seg(0, "active")]);
        sample_speeds(&mut t, &[row("downloading", 1000, 0)], &segs, t0);
        segs.get_mut("a").unwrap()[0].downloaded = 200;
        sample_speeds(
            &mut t,
            &[row("downloading", 1000, 200)],
            &segs,
            t0 + Duration::from_secs(1),
        );
        let dtos = build_dtos(vec![row("downloading", 1000, 200)], &segs, &t);
        assert!((dtos[0].speed - 200.0).abs() < 1.0);
        assert_eq!(dtos[0].eta, 4); // 800 bytes left at 200 B/s
        assert_eq!(dtos[0].segments[0].speed.round(), 200.0);
        assert_eq!(dtos[0].segments[0].status, "streaming");
    }

    #[test]
    fn paused_download_has_no_speed_or_eta() {
        let mut t = SpeedTracker::default();
        t.sample("a", 0, Instant::now());
        let dtos = build_dtos(vec![row("paused", 1000, 10)], &HashMap::new(), &t);
        assert_eq!((dtos[0].speed, dtos[0].eta), (0.0, ETA_UNKNOWN));
    }

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("bystro-dto-{tag}-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn settings_validation() {
        let base = tmp_dir("val");
        let ok = AppSettings::defaults(base.to_string_lossy().into_owned());
        assert!(ok.validate().is_ok());
        assert!(base.is_dir(), "a missing saveDirectory is created");
        assert!(AppSettings {
            max_connections: 0,
            ..ok.clone()
        }
        .validate()
        .is_err());
        assert!(AppSettings {
            max_connections: 33,
            ..ok.clone()
        }
        .validate()
        .is_err());
        for bad in [0, 17] {
            assert!(AppSettings {
                max_simultaneous_downloads: bad,
                ..ok.clone()
            }
            .validate()
            .is_err());
        }
        assert!(AppSettings {
            max_simultaneous_downloads: 16,
            ..ok.clone()
        }
        .validate()
        .is_ok());
        assert_eq!(ok.max_simultaneous_downloads, 3);
        for theme in ["blue", "light"] {
            assert!(AppSettings {
                theme: theme.into(),
                ..ok.clone()
            }
            .validate()
            .is_err());
        }
        assert!(AppSettings {
            global_speed_limit: MAX_SPEED_LIMIT,
            ..ok.clone()
        }
        .validate()
        .is_ok());
        assert!(AppSettings {
            global_speed_limit: MAX_SPEED_LIMIT + 1,
            ..ok.clone()
        }
        .validate()
        .is_err());
        assert!(AppSettings {
            save_directory: "relative/dir".into(),
            ..ok.clone()
        }
        .validate()
        .is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn save_directory_must_be_creatable_and_writable() {
        let base = tmp_dir("dir");
        std::fs::create_dir_all(&base).unwrap();
        let file = base.join("a-file");
        std::fs::write(&file, b"x").unwrap();
        let mk = |p: std::path::PathBuf| AppSettings::defaults(p.to_string_lossy().into_owned());
        // A path below a regular file can never be created.
        assert!(mk(file.join("sub")).validate().is_err());
        // Nested missing directories are created.
        let nested = base.join("x/y/z");
        assert!(mk(nested.clone()).validate().is_ok());
        assert!(nested.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let ro = base.join("ro");
            std::fs::create_dir(&ro).unwrap();
            std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
            let writable_anyway = std::fs::File::create(ro.join("probe")).is_ok(); // root
            if !writable_anyway {
                assert!(mk(ro.clone()).validate().is_err());
            }
            std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn one_bad_stored_field_does_not_reset_the_rest() {
        let d = AppSettings::defaults("/tmp/default-dir".into());
        let s = AppSettings::from_stored(
            r#"{"maxConnections": "lots", "globalSpeedLimit": 5000, "maxSimultaneousDownloads": 99,
                "theme": "light", "saveDirectory": "/srv/files"}"#,
            &d,
        );
        assert_eq!(s.max_connections, d.max_connections); // wrong type -> default
        assert_eq!(s.global_speed_limit, 5000); // kept
        assert_eq!(s.max_simultaneous_downloads, 3); // out of range -> default
        assert_eq!(s.theme, "dark");
        assert_eq!(s.save_directory, "/srv/files");
        // Missing fields and unparseable JSON.
        let s = AppSettings::from_stored(r#"{"maxConnections": 4}"#, &d);
        assert_eq!(
            (s.max_connections, s.save_directory.as_str()),
            (4, "/tmp/default-dir")
        );
        assert_eq!(AppSettings::from_stored("not json", &d), d);
        // The same tolerance applies to incoming payloads that omit fields.
        let p: AppSettings = serde_json::from_str(r#"{"saveDirectory": "/x"}"#).unwrap();
        assert_eq!(p.max_connections, 16);
    }
}
