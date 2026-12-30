// GENERATED from the Rust DTOs by ts-rs (src-tauri/src/ts_export.rs). Do not edit.
// Regenerate: cd src-tauri && UPDATE_TS=1 cargo test --test ts_types

export type SegmentDto = { id: number, start: number, end: number, downloaded: number, speed: number, status: "idle" | "connecting" | "streaming" | "retrying" | "completed", };

export type DownloadDto = { id: string, name: string, url: string, size: number, downloaded: number, status: "idle" | "downloading" | "paused" | "completed" | "failed", speed: number, eta: number, category: "videos" | "documents" | "applications" | "archives" | "other", priority: "high" | "medium" | "low", connectionsCount: number, segments: Array<SegmentDto>, createdAt: string, completedAt: string | null, error: string | null, finalPath: string | null, kind: "http" | "ftp" | "magnet" | "torrent" | "external", 
/**
 * The browser extension handed this download over and the user has not yet pressed Start
 * or Cancel in the confirmation dialog. It is already downloading.
 */
awaitingConfirm: boolean, };

export type AppSettings = { maxConnections: number, 
/**
 * Bytes per second; 0 = unlimited.
 */
globalSpeedLimit: number, 
/**
 * How many downloads may run at once; the rest wait in the queue.
 */
maxSimultaneousDownloads: number, 
/**
 * Only the dark theme is implemented (roadmap 4.16).
 */
theme: "dark", saveDirectory: string, };

export type StateDto = { downloads: Array<DownloadDto>, settings: AppSettings, logs: Array<string>, };

export type Meta = { name: string, 
/**
 * 0 when the server does not report a size.
 */
size: number, supportsRange: boolean, category: string, 
/**
 * True when the link was a web page and yt-dlp found the real media file.
 */
viaResolver: boolean, };

export type DaemonStatusSnapshot = { listening: boolean, port: number, bindError: string | null, 
/**
 * Unix seconds of the last authenticated request from the extension; null = never.
 */
lastExtensionSeen: number | null, };
