// UI types. The wire shapes come from the Rust DTOs (src/generated/bindings.ts, generated
// by ts-rs); this file only re-exports them under the names the components use.
import type {
  AppSettings as GeneratedAppSettings,
  DaemonStatusSnapshot,
  DownloadDto,
  SegmentDto,
  StateDto,
} from "./generated/bindings";

export type DownloadSegment = SegmentDto;
/**
 * `error` / `finalPath` / `kind` are always sent by the backend but stay optional for
 * UI-built rows (a missing `kind` means a plain HTTP download).
 */
export type DownloadItem = Omit<DownloadDto, "error" | "finalPath" | "kind"> & {
  error?: string | null;
  finalPath?: string | null;
  kind?: DownloadDto["kind"];
};

/** `maxSimultaneousDownloads` may be omitted when saving: the backend fills in the default. */
export type AppSettings = Omit<GeneratedAppSettings, "maxSimultaneousDownloads"> & {
  maxSimultaneousDownloads?: number;
};

export type DBState = Omit<StateDto, "downloads" | "settings"> & {
  downloads: DownloadItem[];
  settings: AppSettings;
};

export type DaemonStatus = DaemonStatusSnapshot;
export type { Meta } from "./generated/bindings";
