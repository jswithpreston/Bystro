export interface DownloadSegment {
  id: number;
  start: number;
  end: number;
  downloaded: number;
  speed: number;
  status: "idle" | "connecting" | "streaming" | "retrying" | "completed";
}

export interface DownloadItem {
  id: string;
  name: string;
  url: string;
  size: number;
  downloaded: number;
  status: "idle" | "downloading" | "paused" | "completed" | "failed";
  speed: number;
  eta: number;
  category: "videos" | "documents" | "applications" | "archives" | "other";
  priority: "high" | "medium" | "low";
  connectionsCount: number;
  segments: DownloadSegment[];
  createdAt: string;
  completedAt: string | null;
  error?: string | null;
  finalPath?: string | null;
}

export interface AppSettings {
  maxConnections: number;
  globalSpeedLimit: number; // 0 = unlimited, in bytes/sec
  maxSimultaneousDownloads?: number; // 1..16, default 3 (backend fills it in when absent); extra downloads wait as queued
  // only the dark theme is implemented (roadmap 4.16); the UI has no theme switch
  theme: "dark";
  saveDirectory: string;
}

export interface DBState {
  downloads: DownloadItem[];
  settings: AppSettings;
  logs: string[];
}

export interface DaemonStatus {
  listening: boolean;
  port: number;
  bindError: string | null;
  /** Unix seconds of the last authenticated request from the extension; null = never. */
  lastExtensionSeen: number | null;
}
