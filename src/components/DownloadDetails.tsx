import { Sliders } from "lucide-react";
import type { DownloadItem } from "../types";
import { SegmentVisualizer } from "./SegmentVisualizer";

export function DownloadDetails({
  item,
  logs,
}: {
  item: DownloadItem | undefined;
  logs: string[];
}) {
  return (
    <div className="hidden xl:block w-[460px] border-l border-zinc-900 overflow-y-auto p-6 bg-[#0c0c0e]/30 shrink-0">
      {item ? (
        <div className="space-y-4">
          <div className="flex items-center justify-between border-b border-zinc-900 pb-3">
            <span className="text-xs font-mono text-zinc-400 uppercase tracking-wide">
              ACTIVE CONNECTION STATS
            </span>
            <span className="text-[10px] text-zinc-500 bg-zinc-900 border border-zinc-800 px-1.5 py-0.5 rounded">
              ID: {item.id}
            </span>
          </div>

          <div className="p-4 bg-zinc-900/40 rounded-lg border border-zinc-850 text-xs space-y-2">
            <div className="flex justify-between">
              <span className="text-zinc-500">Filename:</span>
              <span className="text-zinc-200 font-sans truncate max-w-[240px]" title={item.name}>
                {item.name}
              </span>
            </div>
            <div className="flex justify-between">
              <span className="text-zinc-500">Byte Size:</span>
              <span className="text-zinc-200 font-mono">{item.size.toLocaleString()} Bytes</span>
            </div>
          </div>

          <SegmentVisualizer item={item} logs={logs} />
        </div>
      ) : (
        <div className="h-full flex flex-col items-center justify-center text-center text-zinc-600 select-none font-mono text-xs">
          <Sliders className="w-8 h-8 text-zinc-800 mb-2" aria-hidden="true" />
          <span>Select a download to inspect TCP segments in real time.</span>
        </div>
      )}
    </div>
  );
}
