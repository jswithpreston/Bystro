// Display formatters. Pure functions so they can be unit tested.

const UNITS = ["B", "KB", "MB", "GB", "TB", "PB"];

/** 1536 -> "1.5 KB". Negative, NaN and absurdly large values are handled, not indexed out of range. */
export function formatSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const i = Math.max(0, Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), UNITS.length - 1));
  return `${parseFloat((bytes / Math.pow(1024, i)).toFixed(2))} ${UNITS[i]}`;
}

/** Seconds -> "1h 5m". Zero, negative and the legacy 9999 sentinel mean "unknown". */
export function formatETA(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds === 9999 || seconds <= 0) {
    return "Calculating...";
  }
  const s = Math.round(seconds);
  if (s < 60) return `${s}s`;
  const mins = Math.floor(s / 60);
  if (mins < 60) return `${mins}m ${s % 60}s`;
  return `${Math.floor(mins / 60)}h ${mins % 60}m`;
}
