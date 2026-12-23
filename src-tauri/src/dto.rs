// Wire types shared with the React UI (camelCase JSON), plus live speed tracking.

use crate::sqlite_db::{DbDownloadItem, DbSegment};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Instant;

/// Sentinel the UI treats as "unknown ETA".
pub const ETA_UNKNOWN: u64 = 9999;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SegmentDto {
    pub id: usize,
    pub start: u64,
    pub end: u64,
    pub downloaded: u64,
    pub speed: f64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadDto {
    pub id: String,
    pub name: String,
    pub url: String,
    pub size: u64,
    pub downloaded: u64,
    pub status: String,
    pub speed: f64,
    pub eta: u64,
    pub category: String,
    pub priority: String,
    pub connections_count: usize,
    pub segments: Vec<SegmentDto>,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub error: Option<String>,
    pub final_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub max_connections: usize,
    pub global_speed_limit: u64,
    /// How many downloads may run at once; the rest wait in the queue.
    #[serde(default = "default_max_simultaneous")]
    pub max_simultaneous_downloads: usize,
    pub theme: String,
    pub save_directory: String,
}

pub const MAX_SIMULTANEOUS_LIMIT: usize = 16;

fn default_max_simultaneous() -> usize {
    3
}

impl AppSettings {
    pub fn defaults(save_directory: String) -> Self {
        Self {
            max_connections: 16,
            global_speed_limit: 0,
            max_simultaneous_downloads: default_max_simultaneous(),
            theme: "dark".into(),
            save_directory,
        }
    }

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
        if self.theme != "dark" && self.theme != "light" {
            return Err("theme must be \"dark\" or \"light\"".into());
        }
        let dir = std::path::Path::new(&self.save_directory);
        if self.save_directory.len() > 4096 || !dir.is_absolute() {
            return Err("saveDirectory must be an absolute path".into());
        }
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

    #[test]
    fn settings_validation() {
        let ok = AppSettings::defaults("/tmp/x".into());
        assert!(ok.validate().is_ok());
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
        assert!(AppSettings {
            theme: "blue".into(),
            ..ok.clone()
        }
        .validate()
        .is_err());
        assert!(AppSettings {
            save_directory: "relative/dir".into(),
            ..ok
        }
        .validate()
        .is_err());
    }
}
