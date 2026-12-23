import type { ReactNode } from "react";
import {
  Download,
  Plus,
  Cpu,
  Activity,
  Layers,
  Sparkles,
  Chrome,
  Settings as SettingsIcon,
  FileText,
  Video,
  Archive,
} from "lucide-react";

export type Tab = "dashboard" | "ai" | "browser" | "settings";

interface SidebarProps {
  activeTab: Tab;
  onTabChange: (tab: Tab) => void;
  selectedCategory: string;
  onCategoryChange: (id: string) => void;
  downloadCount: number;
  globalSpeedMB: string;
  saveDirectory: string;
  aiEnabled: boolean;
  onAddDownload: () => void;
}

const CATEGORIES: { id: string; label: string; icon: ReactNode }[] = [
  { id: "all", label: "All Packages", icon: <Layers className="w-3.5 h-3.5 text-zinc-400" /> },
  {
    id: "applications",
    label: "Applications",
    icon: <Cpu className="w-3.5 h-3.5 text-sky-400" />,
  },
  { id: "videos", label: "Videos / MP4", icon: <Video className="w-3.5 h-3.5 text-amber-400" /> },
  {
    id: "documents",
    label: "Documents",
    icon: <FileText className="w-3.5 h-3.5 text-indigo-400" />,
  },
  { id: "archives", label: "Archives", icon: <Archive className="w-3.5 h-3.5 text-teal-400" /> },
];

const tabClass = (active: boolean) =>
  `w-full text-left px-3.5 py-2 rounded text-xs font-medium flex items-center justify-between transition-colors cursor-pointer ${
    active
      ? "bg-zinc-900/50 text-zinc-100 border border-zinc-800"
      : "text-zinc-400 hover:text-zinc-200 hover:bg-zinc-900/30 border border-transparent"
  }`;

export function Sidebar({
  activeTab,
  onTabChange,
  selectedCategory,
  onCategoryChange,
  downloadCount,
  globalSpeedMB,
  saveDirectory,
  aiEnabled,
  onAddDownload,
}: SidebarProps) {
  return (
    <aside className="w-64 border-r border-zinc-900 bg-[#0c0c0e] flex flex-col justify-between shrink-0">
      <div>
        <div className="p-5 border-b border-zinc-900 flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <div className="w-7 h-7 rounded bg-emerald-500/10 border border-emerald-500/20 flex items-center justify-center shadow-lg">
              <Download className="w-4 h-4 text-emerald-400" aria-hidden="true" />
            </div>
            <div>
              <span className="font-sans font-bold text-zinc-100 tracking-tight block text-sm">
                Bystro
              </span>
              <span className="text-[9px] text-zinc-500 font-mono block">PRESTRON DOWNLOADER</span>
            </div>
          </div>
          <span className="px-1.5 py-0.5 rounded bg-emerald-500/10 text-emerald-400 font-mono text-[9px] border border-emerald-500/20">
            v2.0
          </span>
        </div>

        <div className="px-3 pt-4">
          <button
            onClick={onAddDownload}
            className="w-full bg-emerald-500 text-zinc-950 hover:bg-emerald-400 font-sans font-semibold text-xs py-2 px-3 rounded flex items-center justify-between active:scale-95 transition-all shadow-md cursor-pointer"
          >
            <span className="flex items-center gap-1.5">
              <Plus className="w-4 h-4 text-zinc-950" aria-hidden="true" /> Add New Download
            </span>
            <kbd className="hidden sm:inline-block bg-zinc-950 text-emerald-400 text-[10px] px-1.5 rounded-sm font-mono border border-emerald-500/20">
              N
            </kbd>
          </button>
        </div>

        <nav className="p-3 space-y-1" aria-label="Main">
          <button
            onClick={() => onTabChange("dashboard")}
            aria-current={activeTab === "dashboard" ? "page" : undefined}
            className={tabClass(activeTab === "dashboard")}
          >
            <span className="flex items-center gap-2.5">
              <Layers className="w-4 h-4" aria-hidden="true" /> Downloads Manager
            </span>
            {downloadCount > 0 && (
              <span className="text-[10px] bg-zinc-800 text-zinc-400 px-1.5 py-0.5 rounded-full border border-zinc-700 font-mono">
                {downloadCount}
              </span>
            )}
          </button>

          {aiEnabled && (
            <button
              onClick={() => onTabChange("ai")}
              aria-current={activeTab === "ai" ? "page" : undefined}
              className={tabClass(activeTab === "ai")}
            >
              <span className="flex items-center gap-2.5">
                <Sparkles className="w-4 h-4 text-emerald-400 animate-pulse" aria-hidden="true" />{" "}
                AI Task Organizer
              </span>
            </button>
          )}

          <button
            onClick={() => onTabChange("browser")}
            aria-current={activeTab === "browser" ? "page" : undefined}
            className={tabClass(activeTab === "browser")}
          >
            <span className="flex items-center gap-2.5">
              <Chrome className="w-4 h-4 text-zinc-400" aria-hidden="true" /> Extension Integration
            </span>
          </button>

          <button
            onClick={() => onTabChange("settings")}
            aria-current={activeTab === "settings" ? "page" : undefined}
            className={tabClass(activeTab === "settings")}
          >
            <span className="flex items-center gap-2.5">
              <SettingsIcon className="w-4 h-4 text-zinc-400" aria-hidden="true" /> Settings
            </span>
          </button>
        </nav>

        {activeTab === "dashboard" && (
          <div className="mt-6">
            <span className="block px-7 text-[10px] font-bold text-zinc-650 tracking-wider uppercase font-mono mb-2">
              Download Categories
            </span>
            <div className="px-3 space-y-1">
              {CATEGORIES.map((cat) => (
                <button
                  key={cat.id}
                  onClick={() => onCategoryChange(cat.id)}
                  aria-pressed={selectedCategory === cat.id}
                  className={`w-full text-left px-3.5 py-1.5 rounded text-[11px] font-sans font-medium flex items-center gap-2 transition-colors cursor-pointer ${
                    selectedCategory === cat.id
                      ? "bg-zinc-900/40 text-emerald-400 border border-emerald-500/10"
                      : "text-zinc-500 hover:text-zinc-300 hover:bg-zinc-900/10 border border-transparent"
                  }`}
                >
                  {cat.icon}
                  {cat.label}
                </button>
              ))}
            </div>
          </div>
        )}
      </div>

      <div className="p-4 border-t border-zinc-900 bg-zinc-950/40 space-y-3.5">
        <div>
          <div className="flex justify-between items-center text-[10px] font-mono text-zinc-500">
            <span>GLOBAL BANDWIDTH</span>
            <span className="text-emerald-400 font-bold flex items-center gap-0.5">
              <Activity className="w-3 h-3 text-emerald-400" aria-hidden="true" />
              {globalSpeedMB} MB/s
            </span>
          </div>
          <div className="h-1 bg-zinc-900 rounded-full mt-2 overflow-hidden">
            <div
              className="h-full bg-emerald-500 transition-all duration-300"
              style={{ width: `${Math.min(100, (parseFloat(globalSpeedMB) / 50) * 100)}%` }}
            />
          </div>
        </div>

        <div className="flex justify-between items-center text-[10px] font-mono text-zinc-500">
          <span>SAVE PATH:</span>
          <span className="text-zinc-400 max-w-[120px] truncate" title={saveDirectory}>
            {saveDirectory || "..."}
          </span>
        </div>
      </div>
    </aside>
  );
}
