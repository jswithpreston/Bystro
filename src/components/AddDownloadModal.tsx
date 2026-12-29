import { useEffect, useRef, useState } from "react";
import { Download, FileDown, Plus, RefreshCw } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import * as api from "../api";
import { formatSize } from "../format";
import type { DownloadItem } from "../types";
import { CategoryIcon } from "./CategoryIcon";

interface AddDownloadModalProps {
  defaultConnections: number;
  onClose: () => void;
  /** Called with the new download's id after the engine accepted it. */
  onCreated: (id: string) => void;
  onError: (err: unknown) => void;
}

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

const LINK_PATTERN = /^(https?:\/\/|ftps?:\/\/|magnet:)/i;

export function AddDownloadModal({
  defaultConnections,
  onClose,
  onCreated,
  onError,
}: AddDownloadModalProps) {
  const [inputUrl, setInputUrl] = useState("");
  const [detectedMeta, setDetectedMeta] = useState<api.LinkMeta | null>(null);
  const [isDetecting, setIsDetecting] = useState(false);
  // why the lookup failed, shown in the dialog (a toast alone disappears before it is read)
  const [lookupError, setLookupError] = useState<string | null>(null);
  const [connectionsCount, setConnectionsCount] = useState(defaultConnections);
  const [priority, setPriority] = useState<DownloadItem["priority"]>("medium");
  const dialogRef = useRef<HTMLDivElement>(null);
  const urlRef = useRef<HTMLInputElement>(null);
  // keeps a slow lookup for an old URL from overwriting the result for the current one
  const lookupSeq = useRef(0);
  // wait until the user stops typing before asking the server (one lookup per link, not per key)
  const lookupTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  // latest onClose without re-running the focus effect (which would steal focus while typing)
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  // Focus management: focus the URL field, trap Tab inside the dialog, close on Escape,
  // and give focus back to whatever opened the dialog.
  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    urlRef.current?.focus();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onCloseRef.current();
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

  // Trigger metadata detection shortly after the user pastes or stops typing a URL
  const handleUrlChange = (url: string) => {
    setInputUrl(url);
    const seq = ++lookupSeq.current;
    clearTimeout(lookupTimer.current);
    setDetectedMeta(null);
    setLookupError(null);
    if (!LINK_PATTERN.test(url.trim())) {
      setIsDetecting(false);
      return;
    }
    setIsDetecting(true);
    lookupTimer.current = setTimeout(async () => {
      try {
        const meta = await api.fetchMeta(url);
        if (seq === lookupSeq.current) setDetectedMeta(meta);
      } catch (err) {
        // never invent metadata: a failed lookup must not silently become a real download
        if (seq === lookupSeq.current) {
          setDetectedMeta(null);
          setLookupError(api.errorMessage(err));
          onError(err);
        }
      } finally {
        if (seq === lookupSeq.current) setIsDetecting(false);
      }
    }, 400);
  };

  // The user explicitly adds a link whose lookup failed: the engine names and sizes it itself.
  const handleAddAnyway = async () => {
    try {
      const id = await api.addDownload({
        url: inputUrl.trim(),
        name: "",
        size: 0,
        category: "other",
        priority,
        connectionsCount,
      });
      onCreated(id);
    } catch (err) {
      onError(err);
    }
  };

  const handleCreate = async () => {
    if (!inputUrl || !detectedMeta) return;
    try {
      const id = await api.addDownload({
        url: inputUrl,
        name: detectedMeta.name,
        size: detectedMeta.size,
        category: detectedMeta.category,
        priority,
        connectionsCount,
      });
      onCreated(id);
    } catch (err) {
      onError(err);
    }
  };

  const handleOpenTorrent = async () => {
    try {
      const picked = await open({
        multiple: false,
        directory: false,
        filters: [{ name: "Torrent", extensions: ["torrent"] }],
      });
      if (typeof picked !== "string" || !picked) return; // dialog cancelled
      onCreated(await api.addTorrentFile(picked));
    } catch (err) {
      onError(err);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-xs select-none">
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="add-download-title"
        aria-describedby="add-download-desc"
        className="w-full max-w-2xl bg-zinc-950 border border-zinc-800 rounded-lg shadow-2xl p-6 font-sans"
      >
        <h3
          id="add-download-title"
          className="text-base font-semibold text-zinc-100 flex items-center gap-2 mb-2"
        >
          <Download className="w-5 h-5 text-emerald-400" aria-hidden="true" />
          Initialize Accelerated Connection Worker
        </h3>
        <p id="add-download-desc" className="text-xs text-zinc-400 mb-5">
          Paste a link: a file (http, https, ftp), a video page, a magnet link or a .torrent URL.
          Bystro looks up the real size and name.
        </p>

        <div className="space-y-4">
          <div>
            <label
              htmlFor="add-url"
              className="block text-[10px] font-mono text-zinc-500 uppercase mb-1"
            >
              Target Resource URL
            </label>
            <input
              id="add-url"
              ref={urlRef}
              type="text"
              value={inputUrl}
              onChange={(e) => handleUrlChange(e.target.value)}
              placeholder="https://example.com/file.zip"
              className="w-full bg-zinc-900 border border-zinc-800 rounded px-3 py-2 text-xs font-mono text-zinc-200 placeholder-zinc-600 focus:outline-hidden focus:border-emerald-500 transition-colors"
            />
          </div>

          {isDetecting && (
            <div
              role="status"
              className="p-3 bg-zinc-900 border border-zinc-850 rounded flex items-center gap-2 font-mono text-xs text-zinc-400"
            >
              <RefreshCw className="w-4 h-4 text-emerald-400 animate-spin" aria-hidden="true" />
              Asking the server for size and range support...
            </div>
          )}

          {lookupError && (
            <div
              role="alert"
              className="p-3 bg-red-950/40 border border-red-900 rounded font-mono text-xs text-red-300 space-y-2"
            >
              <p>Could not look up this link: {lookupError}</p>
              <button
                type="button"
                onClick={handleAddAnyway}
                className="px-2 py-1 border border-red-800 rounded hover:bg-red-900/40 cursor-pointer"
              >
                Add anyway
              </button>
            </div>
          )}

          {detectedMeta && (
            <div className="p-4 bg-zinc-900/40 border border-zinc-850 rounded-lg grid grid-cols-2 gap-4 text-xs font-sans">
              <div>
                <label
                  htmlFor="add-name"
                  className="block text-[10px] font-mono text-zinc-500 uppercase"
                >
                  Local Filename
                </label>
                <input
                  id="add-name"
                  type="text"
                  value={detectedMeta.name}
                  onChange={(e) => setDetectedMeta((p) => (p ? { ...p, name: e.target.value } : p))}
                  className="w-full bg-zinc-950 border border-zinc-800 rounded px-2 py-1 mt-1 text-xs text-zinc-300 font-sans"
                />
              </div>
              <div>
                <span className="block text-[10px] font-mono text-zinc-500 uppercase">
                  Allocated Size
                </span>
                <span className="block mt-1.5 text-zinc-300 font-mono font-semibold">
                  {formatSize(detectedMeta.size)} ({detectedMeta.size.toLocaleString()} Bytes)
                </span>
              </div>
              <div>
                <span className="block text-[10px] font-mono text-zinc-500 uppercase">
                  Category Pack
                </span>
                <span className="mt-1.5 capitalize text-zinc-300 flex items-center gap-1">
                  <CategoryIcon category={detectedMeta.category} /> {detectedMeta.category}
                </span>
              </div>
              {detectedMeta.viaResolver && (
                <div className="col-span-2 text-[11px] font-mono text-emerald-400">
                  Resolved with yt-dlp
                </div>
              )}
              <div>
                <span className="block text-[10px] font-mono text-zinc-500 uppercase">
                  Range requests support
                </span>
                <span className="block mt-1.5 font-bold text-emerald-400">
                  {detectedMeta.supportsRange
                    ? "✓ SUPPORTED (Parallel slicing enabled)"
                    : "✗ UNSUPPORTED (Slower single-thread fallback)"}
                </span>
              </div>
            </div>
          )}

          <div className="grid grid-cols-2 gap-4">
            <div>
              <label
                htmlFor="add-connections"
                className="block text-[10px] font-mono text-zinc-500 uppercase mb-1"
              >
                Worker Segment threads
              </label>
              <select
                id="add-connections"
                value={connectionsCount}
                onChange={(e) => setConnectionsCount(parseInt(e.target.value, 10))}
                disabled={!detectedMeta?.supportsRange}
                className="w-full bg-zinc-900 border border-zinc-800 rounded px-2.5 py-1.5 text-xs text-zinc-300 focus:outline-hidden"
              >
                <option value="4">4 connection loops (Conservative)</option>
                <option value="8">8 connection loops (Standard)</option>
                <option value="16">16 connection loops (High Accelerator)</option>
                <option value="32">32 connection loops (Maximum Threading)</option>
              </select>
            </div>

            <div>
              <label
                htmlFor="add-priority"
                className="block text-[10px] font-mono text-zinc-500 uppercase mb-1"
              >
                Queue priority level
              </label>
              <select
                id="add-priority"
                value={priority}
                onChange={(e) => setPriority(e.target.value as DownloadItem["priority"])}
                className="w-full bg-zinc-900 border border-zinc-800 rounded px-2.5 py-1.5 text-xs text-zinc-300 focus:outline-hidden"
              >
                <option value="low">Low Priority (Idle queue)</option>
                <option value="medium">Medium Priority (Standard)</option>
                <option value="high">High Priority (Bypasses active queues)</option>
              </select>
            </div>
          </div>
        </div>

        <div className="flex justify-end gap-2 mt-6 pt-4 border-t border-zinc-900">
          <button
            type="button"
            onClick={handleOpenTorrent}
            className="mr-auto px-4 py-2 bg-zinc-900 hover:bg-zinc-850 text-zinc-300 rounded text-xs font-sans font-medium flex items-center gap-1 cursor-pointer transition-colors"
          >
            <FileDown className="w-4 h-4" aria-hidden="true" /> Open .torrent file
          </button>
          <button
            onClick={onClose}
            className="px-4 py-2 bg-zinc-900 hover:bg-zinc-850 text-zinc-400 hover:text-zinc-200 rounded text-xs font-sans font-medium cursor-pointer transition-colors"
          >
            Cancel
          </button>
          <button
            onClick={handleCreate}
            disabled={!inputUrl || !detectedMeta}
            className="px-4 py-2 bg-emerald-500 hover:bg-emerald-400 text-zinc-950 font-sans font-semibold rounded text-xs flex items-center gap-1 cursor-pointer disabled:opacity-40"
          >
            <Plus className="w-4 h-4 text-zinc-950 font-bold" aria-hidden="true" /> Start Download
          </button>
        </div>
      </div>
    </div>
  );
}
