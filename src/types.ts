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
  theme: "dark" | "light";
  clipboardMonitoring: boolean;
  tcpOptimization: boolean;
  saveDirectory: string;
}

export interface DBState {
  downloads: DownloadItem[];
  settings: AppSettings;
  logs: string[];
}
