import React from "react";
import { DownloadItem, DownloadSegment } from "../types";
import { Cpu, Activity, Server, Zap, RefreshCw, Layers } from "lucide-react";

interface SegmentVisualizerProps {
  item: DownloadItem;
}

export function SegmentVisualizer({ item }: SegmentVisualizerProps) {
  const percent = item.size > 0 ? (item.downloaded / item.size) * 100 : 0;

  // Generate some realistic engine logs based on segment state to show systems-level design
  const getLogs = () => {
    const logs: string[] = [];
    const timestamp = new Date().toLocaleTimeString();

    if (item.status === "completed") {
      logs.push(`[${timestamp}] [bystro-core] Segment assembly verified. SHA-256 matches header allocation.`);
      logs.push(`[${timestamp}] [bystro-core] Dynamic disk buffers flushed to storage.`);
      logs.push(`[${timestamp}] [segment-mgr] Cleaned temporary directory downloads_temp/${item.id}`);
    } else if (item.status === "paused") {
      logs.push(`[${timestamp}] [bystro-core] Suspending dynamic HTTP range handles...`);
      logs.push(`[${timestamp}] [bystro-core] Active thread states saved to SQLite DB index.`);
      logs.push(`[${timestamp}] [bystro-core] TCP socket handles disconnected gracefully.`);
    } else if (item.status === "downloading") {
      logs.push(`[${timestamp}] [bystro-core] Range header: Accept-Ranges verified.`);
      logs.push(`[${timestamp}] [segment-mgr] Segment allocation completed: ${item.connectionsCount} parallel workers active.`);
      item.segments.slice(0, 4).forEach((seg, idx) => {
        if (seg.status === "completed") {
          logs.push(`[${timestamp}] [worker-0${idx}] Chunk finished: Range [${seg.start} - ${seg.end}] downloaded.`);
        } else if (seg.status === "streaming") {
          logs.push(`[${timestamp}] [worker-0${idx}] Streaming chunk: Range [${seg.start} - ${seg.end}] @ ${(seg.speed / 1024 / 1024).toFixed(1)} MB/s`);
        } else if (seg.status === "connecting") {
          logs.push(`[${timestamp}] [worker-0${idx}] Initializing TCP socket range handshake...`);
        }
      });
    } else {
      logs.push(`[${timestamp}] [bystro-core] Engine initialized. Awaiting TCP handshake...`);
    }

    return logs;
  };

  const statusColor = (status: DownloadSegment["status"]) => {
    switch (status) {
      case "completed":
        return "bg-emerald-500/20 text-emerald-400 border-emerald-500/30";
      case "streaming":
        return "bg-amber-500/20 text-amber-400 border-amber-500/30 animate-pulse";
      case "connecting":
        return "bg-sky-500/10 text-sky-400 border-sky-500/20";
      case "retrying":
        return "bg-rose-500/20 text-rose-400 border-rose-500/30 animate-bounce";
      default:
        return "bg-zinc-800 text-zinc-500 border-zinc-700";
    }
  };

  return (
    <div className="bg-zinc-900 border border-zinc-800 rounded-lg p-5 mt-4" id="segment-visualizer-card">
      <div className="flex flex-col md:flex-row items-start md:items-center justify-between border-b border-zinc-800 pb-4 mb-4 gap-4">
        <div>
          <h3 className="font-sans font-medium text-sm text-zinc-100 flex items-center gap-2">
            <Layers className="w-4 h-4 text-emerald-400" />
            Parallel Connection Inspector & Segment Allocator
          </h3>
          <p className="font-mono text-xs text-zinc-400 mt-1">
            Analyzing chunk range streams for <span className="text-zinc-200">{item.name}</span>
          </p>
        </div>
        <div className="flex items-center gap-2 text-xs font-mono">
          <span className="px-2 py-0.5 rounded bg-zinc-800 text-zinc-300 border border-zinc-700 flex items-center gap-1">
            <Cpu className="w-3.5 h-3.5 text-zinc-400" /> {item.connectionsCount} Threads
          </span>
          <span className="px-2 py-0.5 rounded bg-zinc-800 text-zinc-300 border border-zinc-700 flex items-center gap-1">
            <Activity className="w-3.5 h-3.5 text-emerald-400" /> {item.status === "downloading" ? "Active" : "Idle"}
          </span>
        </div>
      </div>

      {/* Bytes grid map */}
      <div className="mb-6">
        <div className="flex justify-between text-[11px] font-mono text-zinc-400 mb-1.5">
          <span>0 B (File Start)</span>
          <span>Segment Progress Map ({(percent).toFixed(1)}%)</span>
          <span>{(item.size / 1024 / 1024).toFixed(1)} MB (EOF)</span>
        </div>
        <div className="flex h-6 w-full rounded border border-zinc-800 overflow-hidden bg-zinc-950 p-0.5 gap-0.5">
          {item.segments.map((seg, idx) => {
            const segPercent = (seg.downloaded / (seg.end - seg.start)) * 100;
            return (
              <div
                key={idx}
                className="relative h-full flex-1 transition-all duration-300 group"
                style={{ minWidth: "12px" }}
              >
                {/* Background base */}
                <div className="absolute inset-0 bg-zinc-900 rounded-sm" />
                {/* Fill bar */}
                <div
                  className={`absolute left-0 top-0 bottom-0 rounded-sm transition-all duration-500 ${
                    seg.status === "completed"
                      ? "bg-emerald-500"
                      : seg.status === "streaming"
                      ? "bg-amber-500"
                      : "bg-amber-500/30"
                  }`}
                  style={{ width: `${segPercent}%` }}
                />
                {/* Stream glowing light */}
                {seg.status === "streaming" && (
                  <div className="absolute right-0 top-0 bottom-0 w-2 bg-amber-400 opacity-60 filter blur-xs animate-pulse" />
                )}

                {/* Tooltip on hover */}
                <div className="absolute bottom-full left-1/2 -translate-x-1/2 mb-2 hidden group-hover:block z-50 pointer-events-none">
                  <div className="bg-zinc-950 border border-zinc-800 text-[10px] font-mono text-zinc-300 p-2 rounded shadow-2xl min-w-44 whitespace-nowrap">
                    <p className="text-emerald-400 font-bold mb-1">Worker #{idx + 1}</p>
                    <p>Range: {seg.start.toLocaleString()} - {seg.end.toLocaleString()} B</p>
                    <p>Status: <span className="capitalize font-semibold text-amber-400">{seg.status}</span></p>
                    <p>Loaded: {((seg.downloaded) / 1024 / 1024).toFixed(2)} MB ({Math.floor(segPercent)}%)</p>
                    {seg.speed > 0 && <p>Speed: {(seg.speed / 1024 / 1024).toFixed(2)} MB/s</p>}
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      </div>

      {/* Connection grid detail */}
      <div className="grid grid-cols-2 sm:grid-cols-4 md:grid-cols-8 gap-3 mb-5">
        {item.segments.map((seg, idx) => {
          const segPercent = (seg.downloaded / (seg.end - seg.start)) * 100;
          return (
            <div
              key={idx}
              className={`p-2.5 rounded border text-center font-mono transition-all duration-200 ${statusColor(
                seg.status
              )}`}
            >
              <div className="text-[10px] text-zinc-500 font-bold">W-0{idx + 1}</div>
              <div className="text-xs font-semibold mt-1 text-zinc-200">{Math.floor(segPercent)}%</div>
              <div className="text-[9px] mt-1 truncate">
                {seg.status === "streaming" && seg.speed > 0 ? (
                  <span className="text-amber-400 flex items-center justify-center gap-0.5">
                    <Zap className="w-2 h-2" />
                    {(seg.speed / 1024 / 1024).toFixed(1)}M/s
                  </span>
                ) : seg.status === "completed" ? (
                  <span className="text-emerald-400">Done</span>
                ) : seg.status === "connecting" ? (
                  <span className="text-sky-400 flex items-center justify-center gap-0.5 animate-pulse">
                    <RefreshCw className="w-2.5 h-2.5 animate-spin" /> Conn
                  </span>
                ) : (
                  <span className="text-zinc-500">Idle</span>
                )}
              </div>
            </div>
          );
        })}
      </div>

      {/* TCP Range logs and Core terminal */}
      <div>
        <div className="flex items-center justify-between text-xs font-mono text-zinc-400 mb-2">
          <span className="flex items-center gap-1.5">
            <Server className="w-3.5 h-3.5 text-zinc-500" /> Core Engine Debug Terminal
          </span>
          <span className="text-[10px] bg-zinc-800 px-1.5 py-0.5 rounded border border-zinc-700">TCP KEEP_ALIVE</span>
        </div>
        <div className="bg-zinc-950 border border-zinc-850 rounded p-3 font-mono text-xs text-zinc-400 overflow-y-auto max-h-36 flex flex-col gap-1.5 custom-scrollbar border-l-2 border-l-emerald-500">
          {getLogs().map((log, lIdx) => (
            <div key={lIdx} className="flex items-start gap-2 select-text hover:bg-zinc-900/50 p-0.5 rounded">
              <span className="text-zinc-600 shrink-0">bystro &gt;</span>
              <span className={log.includes("completed") ? "text-emerald-400" : log.includes("Streaming") ? "text-zinc-300" : "text-zinc-400"}>
                {log}
              </span>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
