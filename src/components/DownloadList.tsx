import type { KeyboardEvent } from "react";
import {
  Download,
  Play,
  Pause,
  Trash2,
  Activity,
  CheckCircle2,
  FolderOpen,
  ExternalLink,
  RotateCcw,
} from "lucide-react";
import { isQueued } from "../api";
import { formatSize, formatETA } from "../format";
import type { DownloadItem } from "../types";
import { CategoryIcon } from "./CategoryIcon";
import { KindBadge } from "./KindBadge";

interface DownloadListProps {
  items: DownloadItem[];
  selectedId: string | null;
  selectedCategory: string;
  onSelect: (id: string) => void;
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onDelete: (id: string) => void;
  onOpen: (id: string) => void;
  onReveal: (id: string) => void;
  onRetry: (id: string) => void;
  onClearCompleted: () => void;
}

export function DownloadList({
  items,
  selectedId,
  selectedCategory,
  onSelect,
  onPause,
  onResume,
  onDelete,
  onOpen,
  onReveal,
  onRetry,
  onClearCompleted,
}: DownloadListProps) {
  return (
    <div className="flex-1 overflow-y-auto p-6 space-y-4 custom-scrollbar">
      <div className="flex items-center justify-between">
        <h2 className="text-sm font-sans font-semibold text-zinc-200 uppercase tracking-wider">
          {selectedCategory === "all" ? "All Tasks Index" : `${selectedCategory} Records`}
        </h2>
        <div className="flex items-center gap-1">
          <button
            onClick={onClearCompleted}
            className="px-2.5 py-1 text-[10px] font-mono text-zinc-400 hover:text-zinc-200 bg-zinc-900 border border-zinc-850 hover:border-zinc-700 rounded transition-colors"
          >
            Clear Completed
          </button>
        </div>
      </div>

      {items.length > 0 ? (
        <ul className="space-y-2.5" aria-label="Downloads">
          {items.map((item) => (
            <DownloadRow
              key={item.id}
              item={item}
              isSelected={item.id === selectedId}
              onSelect={onSelect}
              onPause={onPause}
              onResume={onResume}
              onDelete={onDelete}
              onOpen={onOpen}
              onReveal={onReveal}
              onRetry={onRetry}
            />
          ))}
        </ul>
      ) : (
        <div className="border border-dashed border-zinc-850 p-12 text-center rounded-lg bg-zinc-950/20 select-none">
          <Download className="w-8 h-8 text-zinc-700 mx-auto mb-3" aria-hidden="true" />
          <p className="text-xs text-zinc-400">No active downloads match current filters.</p>
          <p className="text-[11px] text-zinc-500 mt-1 font-mono">
            Press 'N' or paste a URL to initialize a connection.
          </p>
        </div>
      )}
    </div>
  );
}

interface RowProps {
  item: DownloadItem;
  isSelected: boolean;
  onSelect: (id: string) => void;
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onDelete: (id: string) => void;
  onOpen: (id: string) => void;
  onReveal: (id: string) => void;
  onRetry: (id: string) => void;
}

function DownloadRow({
  item,
  isSelected,
  onSelect,
  onPause,
  onResume,
  onDelete,
  onOpen,
  onReveal,
  onRetry,
}: RowProps) {
  const queued = isQueued(item);
  const percent = item.size > 0 ? (item.downloaded / item.size) * 100 : 0;

  // keyboard operation: Enter / Space on the row itself selects it (not on its inner buttons)
  const onKeyDown = (e: KeyboardEvent<HTMLLIElement>) => {
    if (e.target !== e.currentTarget) return;
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      onSelect(item.id);
    }
  };

  return (
    <li
      tabIndex={0}
      aria-label={item.name}
      aria-current={isSelected ? "true" : undefined}
      onClick={() => onSelect(item.id)}
      onKeyDown={onKeyDown}
      className={`group p-4 rounded-lg border text-left cursor-pointer transition-all duration-200 focus-visible:outline-2 focus-visible:outline-emerald-500 ${
        isSelected
          ? "bg-zinc-900/40 border-emerald-500/25 shadow-xl"
          : "bg-[#0c0c0e]/60 border-zinc-900 hover:border-zinc-850"
      }`}
    >
      <div className="flex items-start justify-between gap-4">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <span className="text-zinc-500 shrink-0">
              <CategoryIcon category={item.category} />
            </span>
            <h4 className="font-sans font-medium text-xs text-zinc-200 truncate group-hover:text-zinc-100 transition-colors">
              {item.name}
            </h4>
            <KindBadge kind={item.kind} />
            <span className="px-1.5 py-0.5 rounded text-[8px] font-mono shrink-0 bg-zinc-800 text-zinc-400 border border-zinc-700 uppercase">
              {item.priority}
            </span>
          </div>
          <p className="text-[10px] text-zinc-500 truncate font-mono mt-1 select-text">
            {item.url}
          </p>
        </div>

        <div className="flex items-center gap-1.5 shrink-0" onClick={(e) => e.stopPropagation()}>
          {item.status === "downloading" || queued ? (
            <button
              onClick={() => onPause(item.id)}
              className="p-1.5 rounded bg-zinc-900 border border-zinc-850 hover:border-zinc-700 text-zinc-400 hover:text-zinc-200 transition-colors"
              title="Pause Stream"
              aria-label={`Pause ${item.name}`}
            >
              <Pause className="w-3.5 h-3.5" aria-hidden="true" />
            </button>
          ) : item.status === "failed" ? (
            <button
              onClick={() => onRetry(item.id)}
              className="px-2 py-1 rounded bg-zinc-900 border border-zinc-850 hover:border-zinc-700 text-zinc-300 text-[10px] font-mono flex items-center gap-1 transition-colors"
              aria-label={`Retry ${item.name}`}
            >
              <RotateCcw className="w-3 h-3" aria-hidden="true" /> Retry
            </button>
          ) : item.status !== "completed" ? (
            <button
              onClick={() => onResume(item.id)}
              className="p-1.5 rounded bg-zinc-900 border border-zinc-850 hover:border-zinc-750 text-zinc-400 hover:text-zinc-200 transition-colors"
              title="Resume Accelerator"
              aria-label={`Resume ${item.name}`}
            >
              <Play className="w-3.5 h-3.5 text-emerald-400" aria-hidden="true" />
            </button>
          ) : (
            <>
              <span
                className="p-1 text-emerald-400 rounded-full bg-emerald-500/10"
                title="Completed"
                role="img"
                aria-label="Completed"
              >
                <CheckCircle2 className="w-3.5 h-3.5" aria-hidden="true" />
              </span>
              <button
                onClick={() => onOpen(item.id)}
                className="px-2 py-1 rounded bg-zinc-900 border border-zinc-850 hover:border-zinc-700 text-zinc-300 text-[10px] font-mono flex items-center gap-1 transition-colors"
                aria-label={`Open ${item.name}`}
              >
                <ExternalLink className="w-3 h-3" aria-hidden="true" /> Open
              </button>
              <button
                onClick={() => onReveal(item.id)}
                className="px-2 py-1 rounded bg-zinc-900 border border-zinc-850 hover:border-zinc-700 text-zinc-300 text-[10px] font-mono flex items-center gap-1 transition-colors"
                aria-label={`Show ${item.name} in folder`}
              >
                <FolderOpen className="w-3 h-3" aria-hidden="true" /> Show in folder
              </button>
            </>
          )}

          <button
            onClick={() => onDelete(item.id)}
            className="p-1.5 rounded bg-zinc-900 border border-zinc-850 hover:border-rose-900/50 text-zinc-500 hover:text-rose-400 transition-colors"
            title="Delete task"
            aria-label={`Delete ${item.name}`}
          >
            <Trash2 className="w-3.5 h-3.5" aria-hidden="true" />
          </button>
        </div>
      </div>

      <div className="mt-3.5">
        <div className="flex justify-between items-center text-[10px] font-mono text-zinc-500 mb-1">
          <span>
            {formatSize(item.downloaded)} / {formatSize(item.size)}
          </span>
          <span className="text-zinc-300 font-semibold">{percent.toFixed(1)}%</span>
        </div>
        <div
          role="progressbar"
          aria-label={`${item.name} progress`}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(percent)}
          className="h-1 w-full bg-zinc-950 rounded-full overflow-hidden border border-zinc-900"
        >
          <div
            className={`h-full transition-all duration-300 ${
              item.status === "completed"
                ? "bg-emerald-500"
                : item.status === "downloading"
                  ? "bg-amber-500"
                  : "bg-zinc-600"
            }`}
            style={{ width: `${percent}%` }}
          />
        </div>
      </div>

      {item.status === "downloading" && (
        <div className="flex items-center gap-4 mt-2.5 text-[10px] font-mono text-zinc-500">
          <span className="text-amber-400 font-bold flex items-center gap-0.5">
            <Activity className="w-3 h-3 text-amber-400" aria-hidden="true" />
            {(item.speed / 1024 / 1024).toFixed(2)} MB/s
          </span>
          <span>ETA: {formatETA(item.eta)}</span>
          <span>{item.connectionsCount} parallel TCP links</span>
        </div>
      )}

      {item.status === "completed" && item.completedAt && (
        <div className="flex items-center gap-2 mt-2.5 text-[10px] font-mono text-zinc-500">
          <span>Finished: {new Date(item.completedAt).toLocaleString()}</span>
        </div>
      )}

      {queued && (
        <div className="flex items-center gap-2 mt-2.5 text-[10px] font-mono text-zinc-500">
          <span className="text-sky-300 bg-sky-500/10 px-1.5 rounded-sm border border-sky-500/30">
            Queued
          </span>
          <span>Waiting for a free download slot</span>
        </div>
      )}

      {item.status === "failed" && (
        <div role="alert" className="mt-2.5 text-[10px] font-mono text-rose-300 select-text">
          Failed: {item.error ?? "unknown error"}
        </div>
      )}

      {item.status === "paused" && (
        <div className="flex items-center gap-2 mt-2.5 text-[10px] font-mono text-zinc-500">
          <span className="text-zinc-400 bg-zinc-800 px-1.5 rounded-sm border border-zinc-700">
            PAUSED
          </span>
          <span>Preserved at {percent.toFixed(0)}% range limit</span>
        </div>
      )}
    </li>
  );
}
