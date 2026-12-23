import type { Ref } from "react";
import { Search } from "lucide-react";
import { AreaChart, Area, ResponsiveContainer, Tooltip } from "recharts";
import type { SpeedPoint } from "../hooks/useSpeedHistory";

interface ToolbarProps {
  searchQuery: string;
  onSearchChange: (q: string) => void;
  searchRef: Ref<HTMLInputElement>;
  speedHistory: SpeedPoint[];
}

export function Toolbar({ searchQuery, onSearchChange, searchRef, speedHistory }: ToolbarProps) {
  return (
    <header className="h-16 border-b border-zinc-900 px-6 flex items-center justify-between shrink-0 bg-[#0c0c0e]">
      <div className="flex items-center gap-4 flex-1 max-w-lg">
        <div className="relative w-full">
          <Search
            className="w-4 h-4 text-zinc-500 absolute left-3.5 top-1/2 -translate-y-1/2"
            aria-hidden="true"
          />
          <input
            ref={searchRef}
            type="text"
            aria-label="Search downloads"
            placeholder="Search packages or server URLs... (Ctrl+K)"
            value={searchQuery}
            onChange={(e) => onSearchChange(e.target.value)}
            className="w-full bg-zinc-950 border border-zinc-850 rounded-full py-1.5 pl-10 pr-4 text-xs text-zinc-200 placeholder-zinc-500 focus:outline-hidden focus:border-emerald-500 transition-colors font-sans"
          />
        </div>
      </div>

      <div className="hidden lg:flex items-center gap-6 text-right select-none pr-4">
        <div>
          <span className="block text-[9px] font-mono text-zinc-500 uppercase">
            Throughput Graph (MB/s)
          </span>
          <div className="w-36 h-8 mt-1">
            <ResponsiveContainer width="100%" height="100%">
              <AreaChart data={speedHistory}>
                <defs>
                  <linearGradient id="speedGrad" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="5%" stopColor="#10b981" stopOpacity={0.4} />
                    <stop offset="95%" stopColor="#10b981" stopOpacity={0} />
                  </linearGradient>
                </defs>
                <Tooltip
                  contentStyle={{
                    background: "#0c0c0e",
                    border: "1px solid #27272a",
                    fontSize: "10px",
                  }}
                  labelStyle={{ color: "#a1a1aa" }}
                />
                <Area
                  type="monotone"
                  dataKey="speed"
                  stroke="#10b981"
                  strokeWidth={1.5}
                  fillOpacity={1}
                  fill="url(#speedGrad)"
                />
              </AreaChart>
            </ResponsiveContainer>
          </div>
        </div>

        <div className="h-8 w-[1px] bg-zinc-850" />

        <div>
          <span className="block text-[9px] font-mono text-zinc-500">MAX POOL LIMIT</span>
          <span className="text-zinc-300 font-bold text-xs">100 MB/s</span>
        </div>
      </div>
    </header>
  );
}
