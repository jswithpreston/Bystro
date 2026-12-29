import type { DownloadItem } from "../types";

/** Badge text per backend. Plain http downloads (and rows without a kind) show nothing. */
export function kindLabel(kind: DownloadItem["kind"]): string | null {
  switch (kind) {
    case "torrent":
      return "Torrent";
    case "magnet":
      return "Magnet";
    case "ftp":
      return "FTP";
    case "external":
      return "Video/tool";
    default:
      return null;
  }
}

export function KindBadge({ kind }: { kind: DownloadItem["kind"] }) {
  const label = kindLabel(kind);
  if (!label) return null;
  return (
    <span
      data-testid="kind-badge"
      className="px-1.5 py-0.5 rounded text-[8px] font-mono shrink-0 bg-emerald-950/60 text-emerald-300 border border-emerald-900 uppercase"
    >
      {label}
    </span>
  );
}
