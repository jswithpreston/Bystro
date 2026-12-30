import { useEffect, useRef } from "react";
import { Activity, AlertTriangle, Download } from "lucide-react";
import { formatETA, formatSize } from "../format";
import type { DownloadItem } from "../types";

interface ConfirmDownloadModalProps {
  item: DownloadItem;
  saveFolder: string;
  onStart: () => void;
  onCancel: () => void;
}

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function hostOf(url: string): string {
  try {
    return new URL(url).host || url;
  } catch {
    return url;
  }
}

/** Asks whether to keep a download the browser extension handed over (it is already running). */
export function ConfirmDownloadModal({
  item,
  saveFolder,
  onStart,
  onCancel,
}: ConfirmDownloadModalProps) {
  const dialogRef = useRef<HTMLDivElement>(null);
  const startRef = useRef<HTMLButtonElement>(null);
  const onCancelRef = useRef(onCancel);
  onCancelRef.current = onCancel;

  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    startRef.current?.focus();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onCancelRef.current();
        return;
      }
      if (e.key !== "Tab") return;
      const dialog = dialogRef.current;
      if (!dialog) return;
      const items = Array.from(dialog.querySelectorAll<HTMLElement>(FOCUSABLE));
      if (items.length === 0) return;
      const first = items[0];
      const last = items[items.length - 1];
      const active = document.activeElement;
      if (!dialog.contains(active)) {
        e.preventDefault();
        first.focus();
      } else if (e.shiftKey && active === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && active === last) {
        e.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      opener?.focus?.();
    };
  }, []);

  const percent = item.size > 0 ? Math.min(100, (item.downloaded / item.size) * 100) : 0;
  const failed = item.status === "failed";

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-xs select-none">
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="confirm-download-title"
        className="w-full max-w-lg bg-zinc-950 border border-zinc-800 rounded-lg shadow-2xl p-6 font-sans"
      >
        <h3
          id="confirm-download-title"
          className="text-base font-semibold text-zinc-100 flex items-center gap-2 mb-4"
        >
          <Download className="w-5 h-5 text-emerald-400" aria-hidden="true" />
          New download from your browser
        </h3>

        <div className="space-y-3 text-xs">
          <div>
            <span className="block text-[10px] font-mono text-zinc-500 uppercase">File</span>
            <span className="block mt-1 text-zinc-200 font-semibold break-all select-text">
              {item.name}
            </span>
          </div>
          <div className="grid grid-cols-2 gap-4">
            <div>
              <span className="block text-[10px] font-mono text-zinc-500 uppercase">From</span>
              <span className="block mt-1 text-zinc-300 font-mono break-all select-text">
                {hostOf(item.url)}
              </span>
            </div>
            <div>
              <span className="block text-[10px] font-mono text-zinc-500 uppercase">Size</span>
              <span className="block mt-1 text-zinc-300 font-mono">
                {item.size > 0 ? formatSize(item.size) : "Size unknown"}
              </span>
            </div>
          </div>
          <div>
            <span className="block text-[10px] font-mono text-zinc-500 uppercase">Save to</span>
            <span className="block mt-1 text-zinc-300 font-mono break-all select-text">
              {saveFolder}
            </span>
          </div>

          <div>
            <div className="flex justify-between items-center text-[10px] font-mono text-zinc-500 mb-1">
              <span>
                {formatSize(item.downloaded)}
                {item.size > 0 ? ` / ${formatSize(item.size)}` : ""}
              </span>
              <span className="text-zinc-300 font-semibold">{percent.toFixed(1)}%</span>
            </div>
            <div
              role="progressbar"
              aria-label="Download progress"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round(percent)}
              className="h-1 w-full bg-zinc-900 rounded-full overflow-hidden border border-zinc-900"
            >
              <div
                className="h-full bg-amber-500 transition-all duration-300"
                style={{ width: `${percent}%` }}
              />
            </div>
            {item.status === "downloading" && (
              <div className="flex items-center gap-4 mt-2 text-[10px] font-mono text-zinc-500">
                <span className="text-amber-400 font-bold flex items-center gap-0.5">
                  <Activity className="w-3 h-3" aria-hidden="true" />
                  {(item.speed / 1024 / 1024).toFixed(2)} MB/s
                </span>
                <span>ETA: {formatETA(item.eta)}</span>
              </div>
            )}
          </div>

          {failed && (
            <div
              role="alert"
              className="p-3 bg-red-950/40 border border-red-900 rounded font-mono text-red-300 flex items-start gap-2 select-text"
            >
              <AlertTriangle className="w-4 h-4 shrink-0" aria-hidden="true" />
              <span>{item.error || "The download failed."}</span>
            </div>
          )}
        </div>

        <div className="flex justify-end gap-2 mt-6 pt-4 border-t border-zinc-900">
          <button
            type="button"
            onClick={onCancel}
            className="px-4 py-2 bg-zinc-900 hover:bg-zinc-850 text-zinc-400 hover:text-zinc-200 rounded text-xs font-sans font-medium cursor-pointer transition-colors"
          >
            Cancel
          </button>
          <button
            type="button"
            ref={startRef}
            onClick={onStart}
            disabled={failed}
            className="px-4 py-2 bg-emerald-500 hover:bg-emerald-400 text-zinc-950 font-sans font-semibold rounded text-xs cursor-pointer disabled:opacity-40"
          >
            Start download
          </button>
        </div>
        <p className="mt-3 text-[11px] text-zinc-500 text-right">
          Cancel stops the download and deletes what was downloaded.
        </p>
      </div>
    </div>
  );
}
