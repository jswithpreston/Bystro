// Single boundary between the React UI and the Rust engine (Tauri IPC + events).

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AppSettings, DBState, DaemonStatus, DownloadItem } from "./types";

export interface LinkMeta {
  name: string;
  size: number;
  supportsRange: boolean;
  category: DownloadItem["category"];
  viaResolver?: boolean;
}

export interface NewDownload {
  url: string;
  name: string;
  size: number;
  category: DownloadItem["category"];
  priority: DownloadItem["priority"];
  connectionsCount: number;
}

/** True when running inside the Tauri webview (false in a plain browser tab). */
export const isEngineAvailable = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Tauri rejects with the Rust `Err(String)`; normalise anything else to a message. */
export const NOT_IN_APP_MESSAGE =
  "This page is open in a web browser, so it cannot reach the Bystro engine. " +
  "Close this tab and use the Bystro desktop window (run `npm run tauri dev`, or launch the installed app).";

export function errorMessage(err: unknown): string {
  const raw = typeof err === "string" ? err : err instanceof Error ? err.message : "";
  // Outside the desktop window Tauri's bridge does not exist and every call throws this.
  if (raw.includes("__TAURI_INTERNALS__") || raw.includes("__TAURI__")) {
    return NOT_IN_APP_MESSAGE;
  }
  return raw || "Unknown error";
}

export const getDaemonStatus = () => invoke<DaemonStatus>("daemon_status");
export const getRpcToken = () => invoke<string>("get_rpc_token");
export const getState = () => invoke<DBState>("get_state");
export const fetchMeta = (url: string) => invoke<LinkMeta>("fetch_meta", { url });
export const addDownload = (req: NewDownload) => invoke<string>("add_download", { req });
/** Add a local .torrent file (an absolute path chosen in the file dialog). */
export const addTorrentFile = (path: string) => invoke<string>("add_torrent_file", { path });
export const pauseDownload = (id: string) => invoke<void>("pause_download", { id });
export const resumeDownload = (id: string) => invoke<void>("resume_download", { id });
export const deleteDownload = (id: string) => invoke<void>("delete_download", { id });
export const openDownload = (id: string) => invoke<void>("open_download", { id });
export const revealDownload = (id: string) => invoke<void>("reveal_download", { id });
export const retryDownload = (id: string) => invoke<void>("retry_download", { id });
export const confirmDownload = (id: string) => invoke<void>("confirm_download", { id });
export const discardDownload = (id: string) => invoke<void>("discard_download", { id });
/** Most recent log lines from the engine, newest first. */
export const getLogs = (limit = 200) => invoke<string[]>("get_logs", { limit });
export const clearCompleted = () => invoke<number>("clear_completed");
export const saveSettings = (settings: AppSettings) =>
  invoke<AppSettings>("save_settings", { settings });
export const aiOrganize = (prompt: string) => invoke<string>("ai_organize", { prompt });

/** Subscribe to live download snapshots pushed by the engine. */
export const onProgress = (cb: (downloads: DownloadItem[]) => void): Promise<UnlistenFn> =>
  listen<DownloadItem[]>("download://progress", (e) => cb(e.payload));

/**
 * The engine reports "queued" for downloads waiting for a free slot (maxSimultaneousDownloads).
 * The shared DownloadItem type predates it, so compare through string here.
 */
export const isQueued = (d: Pick<DownloadItem, "status">): boolean =>
  (d.status as string) === "queued";
