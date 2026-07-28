import React, { useState, useEffect, useRef } from "react";
import { DownloadItem, AppSettings, DBState } from "./types";
import { SegmentVisualizer } from "./components/SegmentVisualizer";
import { DevDocs } from "./components/DevDocs";
import { AIOrganizer } from "./components/AIOrganizer";
import { AIScheduler } from "./components/AIScheduler";
import { BrowserIntegration } from "./components/BrowserIntegration";
import { SettingsPanel } from "./components/SettingsPanel";
import {
  Download,
  Search,
  Plus,
  Play,
  Pause,
  Trash2,
  Cpu,
  Activity,
  Layers,
  ChevronRight,
  Sparkles,
  Clock,
  Chrome,
  Settings as SettingsIcon,
  BookOpen,
  Volume2,
  FolderOpen,
  HelpCircle,
  FileText,
  Video,
  Archive,
  Terminal,
  RefreshCw,
  Sliders,
  CheckCircle2,
  Globe
} from "lucide-react";

// Recharts imports for rolling bandwidth visualization
import { AreaChart, Area, XAxis, YAxis, ResponsiveContainer, Tooltip } from "recharts";

export default function App() {
  const [state, setState] = useState<DBState>({
    downloads: [],
    settings: {
      maxConnections: 16,
      globalSpeedLimit: 0,
      theme: "dark",
      clipboardMonitoring: true,
      tcpOptimization: true,
      saveDirectory: "/home/user/Downloads/Bystro",
    },
    logs: [],
  });

  const [activeTab, setActiveTab] = useState<"dashboard" | "ai" | "scheduler" | "browser" | "settings" | "docs">("dashboard");
  const [selectedCategory, setSelectedCategory] = useState<string>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedDownloadId, setSelectedDownloadId] = useState<string | null>(null);

  // New download modal states
  const [showAddModal, setShowAddModal] = useState(false);
  const [inputUrl, setInputUrl] = useState("");
  const [detectedMeta, setDetectedMeta] = useState<{
    name: string;
    size: number;
    supportsRange: boolean;
    category: DownloadItem["category"];
  } | null>(null);
  const [isDetecting, setIsDetecting] = useState(false);
  const [connectionsCount, setConnectionsCount] = useState(16);
  const [priority, setPriority] = useState<DownloadItem["priority"]>("medium");
  const [isSimulated, setIsSimulated] = useState(true);

  // Roll graph data (holding last 15 ticks)
  const [speedHistory, setSpeedHistory] = useState<any[]>(
    Array.from({ length: 15 }, (_, i) => ({ time: i, speed: 0 }))
  );

  const searchInputRef = useRef<HTMLInputElement>(null);

  // Fetch engine state from server
  const fetchState = async () => {
    try {
      const res = await fetch("/api/state");
      const data: DBState = await res.json();
      setState(data);

      // Set default selected download to first item if none selected
      if (!selectedDownloadId && data.downloads.length > 0) {
        setSelectedDownloadId(data.downloads[0].id);
      }
    } catch (err) {
      console.error("Failed to fetch state", err);
    }
  };

  // Poll state every 1s
  useEffect(() => {
    fetchState();
    const interval = setInterval(() => {
      fetchState();
    }, 1000);
    return () => clearInterval(interval);
  }, [selectedDownloadId]);

  // Update speed graph history when state updates
  useEffect(() => {
    const totalSpeed = state.downloads
      .filter((d) => d.status === "downloading")
      .reduce((acc, curr) => acc + curr.speed, 0);

    const speedInMB = totalSpeed / 1024 / 1024; // MB/s

    setSpeedHistory((prev) => {
      const next = [...prev.slice(1), { time: Date.now(), speed: parseFloat(speedInMB.toFixed(2)) }];
      return next;
    });
  }, [state.downloads]);

  // Handle global keybindings
  useEffect(() => {
    const handleKeys = (e: KeyboardEvent) => {
      // Ctrl+K to search
      if ((e.ctrlKey || e.metaKey) && e.key === "k") {
        e.preventDefault();
        searchInputRef.current?.focus();
      }
      // N to create download
      if (e.key === "n" && !showAddModal && document.activeElement?.tagName !== "INPUT") {
        e.preventDefault();
        openAddModal();
      }
    };
    window.addEventListener("keydown", handleKeys);
    return () => window.removeEventListener("keydown", handleKeys);
  }, [showAddModal]);

  // Trigger metadata detection when user pastes a URL
  const handleUrlChange = async (url: string) => {
    setInputUrl(url);
    if (!url || !url.startsWith("http")) {
      setDetectedMeta(null);
      return;
    }

    setIsDetecting(true);
    setDetectedMeta(null);
    try {
      const response = await fetch("/api/fetch-meta", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ url }),
      });
      const meta = await response.json();
      setDetectedMeta(meta);
    } catch (err) {
      console.error("Meta parse error", err);
      // Fallback
      setDetectedMeta({
        name: "file_download_" + Math.floor(Math.random() * 1000) + ".bin",
        size: 104857600, // 100MB
        supportsRange: true,
        category: "other",
      });
    } finally {
      setIsDetecting(false);
    }
  };

  const openAddModal = () => {
    setInputUrl("");
    setDetectedMeta(null);
    setConnectionsCount(state.settings.maxConnections);
    setPriority("medium");
    setIsSimulated(true);
    setShowAddModal(true);
  };

  const handleCreateDownload = async () => {
    if (!inputUrl || !detectedMeta) return;

    try {
      const res = await fetch("/api/downloads", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          url: inputUrl,
          name: detectedMeta.name,
          size: detectedMeta.size,
          category: detectedMeta.category,
          priority,
          connectionsCount,
          isSimulated,
        }),
      });

      const newItem = await res.json();
      setSelectedDownloadId(newItem.id);
      setShowAddModal(false);
      fetchState();
    } catch (err) {
      console.error("Create download failed", err);
    }
  };

  // Add sample seed links
  const seedDemoDownload = (type: "ubuntu" | "matrix" | "dataset") => {
    let url = "";
    let name = "";
    let size = 0;
    let category: DownloadItem["category"] = "other";

    if (type === "ubuntu") {
      url = "https://releases.ubuntu.com/26.04/ubuntu-26.04-desktop-amd64.iso";
      name = "ubuntu-26.04-desktop-amd64.iso";
      size = 4935000000;
      category = "applications";
    } else if (type === "matrix") {
      url = "https://prestron-academy.org/courses/rust/systems_engine_overview.mp4";
      name = "Systems_Engine_Overview_Lecture.mp4";
      size = 840000000;
      category = "videos";
    } else {
      url = "https://archive.org/download/databases/sqlite_manual.zip";
      name = "SQLite_Relational_Manual.zip";
      size = 285000000;
      category = "archives";
    }

    setInputUrl(url);
    setDetectedMeta({
      name,
      size,
      supportsRange: true,
      category,
    });
  };

  // Download actions
  const pauseDownload = async (id: string) => {
    try {
      await fetch(`/api/downloads/${id}/pause`, { method: "POST" });
      fetchState();
    } catch (err) {
      console.error(err);
    }
  };

  const resumeDownload = async (id: string) => {
    try {
      await fetch(`/api/downloads/${id}/resume`, { method: "POST" });
      fetchState();
    } catch (err) {
      console.error(err);
    }
  };

  const deleteDownload = async (id: string) => {
    try {
      await fetch(`/api/downloads/${id}`, { method: "DELETE" });
      if (selectedDownloadId === id) {
        setSelectedDownloadId(null);
      }
      fetchState();
    } catch (err) {
      console.error(err);
    }
  };

  const handleSaveSettings = async (newSettings: AppSettings) => {
    try {
      await fetch("/api/settings", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(newSettings),
      });
      fetchState();
    } catch (err) {
      console.error(err);
    }
  };

  const clearCompleted = async () => {
    try {
      await fetch("/api/downloads/clear-completed", { method: "POST" });
      fetchState();
    } catch (err) {
      console.error(err);
    }
  };

  // Filter downloads
  const filteredDownloads = state.downloads.filter((item) => {
    const matchesCategory = selectedCategory === "all" || item.category === selectedCategory;
    const matchesSearch = item.name.toLowerCase().includes(searchQuery.toLowerCase()) || item.url.toLowerCase().includes(searchQuery.toLowerCase());
    return matchesCategory && matchesSearch;
  });

  const selectedDownload = state.downloads.find((d) => d.id === selectedDownloadId);

  // Compute stats
  const activeDownloads = state.downloads.filter((d) => d.status === "downloading");
  const globalSpeedBytes = activeDownloads.reduce((acc, curr) => acc + curr.speed, 0);
  const globalSpeedMB = (globalSpeedBytes / 1024 / 1024).toFixed(1);

  const formatSize = (bytes: number) => {
    if (bytes === 0) return "0 B";
    const k = 1024;
    const sizes = ["B", "KB", "MB", "GB", "TB"];
    const i = Math.floor(Math.log(bytes) / Math.log(k));
    return parseFloat((bytes / Math.pow(k, i)).toFixed(2)) + " " + sizes[i];
  };

  const formatETA = (seconds: number) => {
    if (seconds === 9999 || seconds <= 0) return "Calculating...";
    if (seconds < 60) return `${seconds}s`;
    const mins = Math.floor(seconds / 60);
    const secs = seconds % 60;
    if (mins < 60) return `${mins}m ${secs}s`;
    const hrs = Math.floor(mins / 60);
    const remMins = mins % 60;
    return `${hrs}h ${remMins}m`;
  };

  const getCategoryIcon = (category: string) => {
    switch (category) {
      case "videos":
        return <Video className="w-3.5 h-3.5" />;
      case "documents":
        return <FileText className="w-3.5 h-3.5" />;
      case "archives":
        return <Archive className="w-3.5 h-3.5" />;
      default:
        return <Globe className="w-3.5 h-3.5" />;
    }
  };

  return (
    <div className="flex h-screen bg-[#08080a] text-zinc-300 font-sans antialiased overflow-hidden select-none">
      {/* 1. Left Sidebar Navigation (Linear / Raycast inspired) */}
      <aside className="w-64 border-r border-zinc-900 bg-[#0c0c0e] flex flex-col justify-between shrink-0">
        <div>
          {/* Brand header */}
          <div className="p-5 border-b border-zinc-900 flex items-center justify-between">
            <div className="flex items-center gap-2.5">
              <div className="w-7 h-7 rounded bg-emerald-500/10 border border-emerald-500/20 flex items-center justify-center shadow-lg">
                <Download className="w-4 h-4 text-emerald-400" />
              </div>
              <div>
                <span className="font-sans font-bold text-zinc-100 tracking-tight block text-sm">Bystro</span>
                <span className="text-[9px] text-zinc-500 font-mono block">PRESTRON DOWNLOADER</span>
              </div>
            </div>
            <span className="px-1.5 py-0.5 rounded bg-emerald-500/10 text-emerald-400 font-mono text-[9px] border border-emerald-500/20">
              v2.0
            </span>
          </div>

          {/* Action buttons */}
          <div className="px-3 pt-4">
            <button
              onClick={openAddModal}
              className="w-full bg-emerald-500 text-zinc-950 hover:bg-emerald-400 font-sans font-semibold text-xs py-2 px-3 rounded flex items-center justify-between active:scale-95 transition-all shadow-md cursor-pointer"
            >
              <span className="flex items-center gap-1.5">
                <Plus className="w-4 h-4 text-zinc-950" /> Add New Download
              </span>
              <kbd className="hidden sm:inline-block bg-zinc-950 text-emerald-400 text-[10px] px-1.5 rounded-sm font-mono border border-emerald-500/20">
                N
              </kbd>
            </button>
          </div>

          {/* Nav Tabs */}
          <nav className="p-3 space-y-1">
            <button
              onClick={() => setActiveTab("dashboard")}
              className={`w-full text-left px-3.5 py-2 rounded text-xs font-medium flex items-center justify-between transition-colors cursor-pointer ${
                activeTab === "dashboard"
                  ? "bg-zinc-900/50 text-zinc-100 border border-zinc-800"
                  : "text-zinc-400 hover:text-zinc-200 hover:bg-zinc-900/30 border border-transparent"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <Layers className="w-4 h-4" /> Downloads Manager
              </span>
              {state.downloads.length > 0 && (
                <span className="text-[10px] bg-zinc-800 text-zinc-400 px-1.5 py-0.5 rounded-full border border-zinc-700 font-mono">
                  {state.downloads.length}
                </span>
              )}
            </button>

            <button
              onClick={() => setActiveTab("ai")}
              className={`w-full text-left px-3.5 py-2 rounded text-xs font-medium flex items-center justify-between transition-colors cursor-pointer ${
                activeTab === "ai"
                  ? "bg-zinc-900/50 text-zinc-100 border border-zinc-800"
                  : "text-zinc-400 hover:text-zinc-200 hover:bg-zinc-900/30 border border-transparent"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <Sparkles className="w-4 h-4 text-emerald-400 animate-pulse" /> AI Task Organizer
              </span>
            </button>

            <button
              onClick={() => setActiveTab("scheduler")}
              className={`w-full text-left px-3.5 py-2 rounded text-xs font-medium flex items-center justify-between transition-colors cursor-pointer ${
                activeTab === "scheduler"
                  ? "bg-zinc-900/50 text-zinc-100 border border-zinc-800"
                  : "text-zinc-400 hover:text-zinc-200 hover:bg-zinc-900/30 border border-transparent"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <Clock className="w-4 h-4 text-zinc-400" /> Automation Scheduler
              </span>
            </button>

            <button
              onClick={() => setActiveTab("browser")}
              className={`w-full text-left px-3.5 py-2 rounded text-xs font-medium flex items-center justify-between transition-colors cursor-pointer ${
                activeTab === "browser"
                  ? "bg-zinc-900/50 text-zinc-100 border border-zinc-800"
                  : "text-zinc-400 hover:text-zinc-200 hover:bg-zinc-900/30 border border-transparent"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <Chrome className="w-4 h-4 text-zinc-400" /> Extension Integration
              </span>
            </button>

            <button
              onClick={() => setActiveTab("settings")}
              className={`w-full text-left px-3.5 py-2 rounded text-xs font-medium flex items-center justify-between transition-colors cursor-pointer ${
                activeTab === "settings"
                  ? "bg-zinc-900/50 text-zinc-100 border border-zinc-800"
                  : "text-zinc-400 hover:text-zinc-200 hover:bg-zinc-900/30 border border-transparent"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <SettingsIcon className="w-4 h-4 text-zinc-400" /> Engine & SQLite Settings
              </span>
            </button>

            <button
              onClick={() => setActiveTab("docs")}
              className={`w-full text-left px-3.5 py-2 rounded text-xs font-medium flex items-center justify-between transition-colors cursor-pointer ${
                activeTab === "docs"
                  ? "bg-zinc-900/50 text-zinc-100 border border-zinc-800"
                  : "text-zinc-400 hover:text-zinc-200 hover:bg-zinc-900/30 border border-transparent"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <BookOpen className="w-4 h-4 text-zinc-400" /> Rust Architecture Specs
              </span>
            </button>
          </nav>

          {/* Sub categories section for Dashboard */}
          {activeTab === "dashboard" && (
            <div className="mt-6">
              <span className="block px-7 text-[10px] font-bold text-zinc-650 tracking-wider uppercase font-mono mb-2">
                Download Categories
              </span>
              <div className="px-3 space-y-1">
                {[
                  { id: "all", label: "All Packages", icon: <Layers className="w-3.5 h-3.5 text-zinc-400" /> },
                  { id: "applications", label: "Applications", icon: <Cpu className="w-3.5 h-3.5 text-sky-400" /> },
                  { id: "videos", label: "Videos / MP4", icon: <Video className="w-3.5 h-3.5 text-amber-400" /> },
                  { id: "documents", label: "Documents", icon: <FileText className="w-3.5 h-3.5 text-indigo-400" /> },
                  { id: "archives", label: "Archives", icon: <Archive className="w-3.5 h-3.5 text-teal-400" /> },
                ].map((cat) => (
                  <button
                    key={cat.id}
                    onClick={() => setSelectedCategory(cat.id)}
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

        {/* Global speed widget footer */}
        <div className="p-4 border-t border-zinc-900 bg-zinc-950/40 space-y-3.5">
          <div>
            <div className="flex justify-between items-center text-[10px] font-mono text-zinc-500">
              <span>GLOBAL BANDWIDTH</span>
              <span className="text-emerald-400 font-bold flex items-center gap-0.5">
                <Activity className="w-3 h-3 text-emerald-400" />
                {globalSpeedMB} MB/s
              </span>
            </div>
            {/* Speed indicator bar */}
            <div className="h-1 bg-zinc-900 rounded-full mt-2 overflow-hidden">
              <div
                className="h-full bg-emerald-500 transition-all duration-300"
                style={{ width: `${Math.min(100, (parseFloat(globalSpeedMB) / 50) * 100)}%` }}
              />
            </div>
          </div>

          <div className="flex justify-between items-center text-[10px] font-mono text-zinc-500">
            <span>SAVE PATH:</span>
            <span className="text-zinc-400 max-w-[120px] truncate" title={state.settings.saveDirectory}>
              ~/Downloads/Bystro
            </span>
          </div>
        </div>
      </aside>

      {/* 2. Main Content Canvas */}
      <main className="flex-1 flex flex-col min-w-0 bg-[#08080a] relative overflow-hidden">
        {/* Main tabs routers */}
        {activeTab === "dashboard" && (
          <div className="flex-1 flex flex-col overflow-hidden">
            {/* Top Toolbar / Dashboard Header */}
            <header className="h-16 border-b border-zinc-900 px-6 flex items-center justify-between shrink-0 bg-[#0c0c0e]">
              <div className="flex items-center gap-4 flex-1 max-w-lg">
                <div className="relative w-full">
                  <Search className="w-4 h-4 text-zinc-500 absolute left-3.5 top-1/2 -translate-y-1/2" />
                  <input
                    ref={searchInputRef}
                    type="text"
                    placeholder="Search packages or server URLs... (Ctrl+K)"
                    value={searchQuery}
                    onChange={(e) => setSearchQuery(e.target.value)}
                    className="w-full bg-zinc-950 border border-zinc-850 rounded-full py-1.5 pl-10 pr-4 text-xs text-zinc-200 placeholder-zinc-500 focus:outline-hidden focus:border-emerald-500 transition-colors font-sans"
                  />
                </div>
              </div>

              {/* Rolling network throughput statistics */}
              <div className="hidden lg:flex items-center gap-6 text-right select-none pr-4">
                <div>
                  <span className="block text-[9px] font-mono text-zinc-500 uppercase">Throughput Graph (MB/s)</span>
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
                          contentStyle={{ background: "#0c0c0e", border: "1px solid #27272a", fontSize: "10px" }}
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

            {/* Split layout: Download items list on left, connection visualizer on right */}
            <div className="flex-1 flex overflow-hidden">
              {/* Left pane: Download items list */}
              <div className="flex-1 overflow-y-auto p-6 space-y-4 custom-scrollbar">
                <div className="flex items-center justify-between">
                  <h2 className="text-sm font-sans font-semibold text-zinc-200 uppercase tracking-wider">
                    {selectedCategory === "all" ? "All Tasks Index" : `${selectedCategory} Records`}
                  </h2>
                  <div className="flex items-center gap-1">
                    <button
                      onClick={clearCompleted}
                      className="px-2.5 py-1 text-[10px] font-mono text-zinc-400 hover:text-zinc-200 bg-zinc-900 border border-zinc-850 hover:border-zinc-700 rounded transition-colors"
                    >
                      Clear Completed
                    </button>
                  </div>
                </div>

                {filteredDownloads.length > 0 ? (
                  <div className="space-y-2.5">
                    {filteredDownloads.map((item) => {
                      const isSelected = item.id === selectedDownloadId;
                      const percent = item.size > 0 ? (item.downloaded / item.size) * 100 : 0;

                      return (
                        <div
                          key={item.id}
                          onClick={() => setSelectedDownloadId(item.id)}
                          className={`group p-4 rounded-lg border text-left cursor-pointer transition-all duration-200 ${
                            isSelected
                              ? "bg-zinc-900/40 border-emerald-500/25 shadow-xl"
                              : "bg-[#0c0c0e]/60 border-zinc-900 hover:border-zinc-850"
                          }`}
                        >
                          <div className="flex items-start justify-between gap-4">
                            <div className="min-w-0 flex-1">
                              {/* File title and category badge */}
                              <div className="flex items-center gap-2">
                                <span className="text-zinc-500 shrink-0">
                                  {getCategoryIcon(item.category)}
                                </span>
                                <h4 className="font-sans font-medium text-xs text-zinc-200 truncate group-hover:text-zinc-100 transition-colors">
                                  {item.name}
                                </h4>
                                <span className="px-1.5 py-0.5 rounded text-[8px] font-mono shrink-0 bg-zinc-800 text-zinc-400 border border-zinc-700 uppercase">
                                  {item.priority}
                                </span>
                              </div>
                              <p className="text-[10px] text-zinc-500 truncate font-mono mt-1 select-text">
                                {item.url}
                              </p>
                            </div>

                            {/* Download status / controls */}
                            <div className="flex items-center gap-1.5 shrink-0" onClick={(e) => e.stopPropagation()}>
                              {item.status === "downloading" ? (
                                <button
                                  onClick={() => pauseDownload(item.id)}
                                  className="p-1.5 rounded bg-zinc-900 border border-zinc-850 hover:border-zinc-700 text-zinc-400 hover:text-zinc-200 transition-colors"
                                  title="Pause Stream"
                                >
                                  <Pause className="w-3.5 h-3.5" />
                                </button>
                              ) : item.status !== "completed" ? (
                                <button
                                  onClick={() => resumeDownload(item.id)}
                                  className="p-1.5 rounded bg-zinc-900 border border-zinc-850 hover:border-zinc-750 text-zinc-400 hover:text-zinc-200 transition-colors"
                                  title="Resume Accelerator"
                                >
                                  <Play className="w-3.5 h-3.5 text-emerald-400" />
                                </button>
                              ) : (
                                <span className="p-1 text-emerald-400 rounded-full bg-emerald-500/10" title="Completed">
                                  <CheckCircle2 className="w-3.5 h-3.5" />
                                </span>
                              )}

                              <button
                                onClick={() => deleteDownload(item.id)}
                                className="p-1.5 rounded bg-zinc-900 border border-zinc-850 hover:border-rose-900/50 text-zinc-500 hover:text-rose-400 transition-colors"
                                title="Delete task"
                              >
                                <Trash2 className="w-3.5 h-3.5" />
                              </button>
                            </div>
                          </div>

                          {/* Dynamic Progress percentage bar */}
                          <div className="mt-3.5">
                            <div className="flex justify-between items-center text-[10px] font-mono text-zinc-500 mb-1">
                              <span>
                                {formatSize(item.downloaded)} / {formatSize(item.size)}
                              </span>
                              <span className="text-zinc-300 font-semibold">{percent.toFixed(1)}%</span>
                            </div>
                            <div className="h-1 w-full bg-zinc-950 rounded-full overflow-hidden border border-zinc-900">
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

                          {/* Sub stats row */}
                          {item.status === "downloading" && (
                            <div className="flex items-center gap-4 mt-2.5 text-[10px] font-mono text-zinc-500">
                              <span className="text-amber-400 font-bold flex items-center gap-0.5">
                                <Activity className="w-3 h-3 text-amber-400" />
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

                          {item.status === "paused" && (
                            <div className="flex items-center gap-2 mt-2.5 text-[10px] font-mono text-zinc-500">
                              <span className="text-zinc-400 bg-zinc-800 px-1.5 rounded-sm border border-zinc-700">PAUSED</span>
                              <span>Preserved at {percent.toFixed(0)}% range limit</span>
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                ) : (
                  <div className="border border-dashed border-zinc-850 p-12 text-center rounded-lg bg-zinc-950/20 select-none">
                    <Download className="w-8 h-8 text-zinc-700 mx-auto mb-3" />
                    <p className="text-xs text-zinc-400">No active downloads match current filters.</p>
                    <p className="text-[11px] text-zinc-500 mt-1 font-mono">Press 'N' or paste a URL to initialize a connection.</p>
                  </div>
                )}
              </div>

              {/* Right pane: Dedicated Thread Segment Visualizer */}
              <div className="hidden xl:block w-[460px] border-l border-zinc-900 overflow-y-auto p-6 bg-[#0c0c0e]/30 shrink-0">
                {selectedDownload ? (
                  <div className="space-y-4">
                    <div className="flex items-center justify-between border-b border-zinc-900 pb-3">
                      <span className="text-xs font-mono text-zinc-400 uppercase tracking-wide">ACTIVE CONNECTION STATS</span>
                      <span className="text-[10px] text-zinc-500 bg-zinc-900 border border-zinc-800 px-1.5 py-0.5 rounded">ID: {selectedDownload.id}</span>
                    </div>

                    <div className="p-4 bg-zinc-900/40 rounded-lg border border-zinc-850 text-xs space-y-2">
                      <div className="flex justify-between"><span className="text-zinc-500">Filename:</span><span className="text-zinc-200 font-sans truncate max-w-[240px]" title={selectedDownload.name}>{selectedDownload.name}</span></div>
                      <div className="flex justify-between"><span className="text-zinc-500">Byte Size:</span><span className="text-zinc-200 font-mono">{selectedDownload.size.toLocaleString()} Bytes</span></div>
                      <div className="flex justify-between"><span className="text-zinc-500">TCP Mode:</span><span className="text-zinc-200 font-sans">{selectedDownload.isSimulated ? "Simulated Segment Pool" : "Direct TCP Channel"}</span></div>
                    </div>

                    <SegmentVisualizer item={selectedDownload} />
                  </div>
                ) : (
                  <div className="h-full flex flex-col items-center justify-center text-center text-zinc-600 select-none font-mono text-xs">
                    <Sliders className="w-8 h-8 text-zinc-800 mb-2" />
                    <span>Select a download to inspect TCP segments in real time.</span>
                  </div>
                )}
              </div>
            </div>
          </div>
        )}

        {activeTab === "ai" && (
          <div className="flex-1 overflow-y-auto p-6 max-w-5xl mx-auto w-full custom-scrollbar">
            <AIOrganizer />
          </div>
        )}

        {activeTab === "scheduler" && (
          <div className="flex-1 overflow-y-auto p-6 max-w-5xl mx-auto w-full custom-scrollbar">
            <AIScheduler />
          </div>
        )}

        {activeTab === "browser" && (
          <div className="flex-1 overflow-y-auto p-6 max-w-5xl mx-auto w-full custom-scrollbar">
            <BrowserIntegration />
          </div>
        )}

        {activeTab === "settings" && (
          <div className="flex-1 overflow-y-auto p-6 max-w-5xl mx-auto w-full custom-scrollbar">
            <SettingsPanel
              settings={state.settings}
              onSaveSettings={handleSaveSettings}
              downloads={state.downloads}
              logs={state.logs}
              onClearCompleted={clearCompleted}
            />
          </div>
        )}

        {activeTab === "docs" && (
          <div className="flex-1 overflow-y-auto p-6 max-w-5xl mx-auto w-full custom-scrollbar">
            <DevDocs />
          </div>
        )}
      </main>

      {/* 3. New Download Intercept Modal */}
      {showAddModal && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-xs select-none">
          <div className="w-full max-w-2xl bg-zinc-950 border border-zinc-800 rounded-lg shadow-2xl p-6 font-sans">
            <h3 className="text-base font-semibold text-zinc-100 flex items-center gap-2 mb-2">
              <Download className="w-5 h-5 text-emerald-400" />
              Initialize Accelerated Connection Worker
            </h3>
            <p className="text-xs text-zinc-400 mb-5">
              Enter any file URL or select one of Prestron's pre-configured high-performance demo files.
            </p>

            <div className="space-y-4">
              {/* Preset Seed buttons */}
              <div>
                <label className="block text-[10px] font-mono text-zinc-500 uppercase mb-2">Quick Seed Presets</label>
                <div className="flex flex-wrap gap-2">
                  <button
                    onClick={() => seedDemoDownload("ubuntu")}
                    className="px-2.5 py-1 text-xs font-sans rounded bg-zinc-900 border border-zinc-800 hover:border-emerald-500/40 hover:text-emerald-400 cursor-pointer transition-all"
                  >
                    Ubuntu desktop ISO (4.9 GB)
                  </button>
                  <button
                    onClick={() => seedDemoDownload("matrix")}
                    className="px-2.5 py-1 text-xs font-sans rounded bg-zinc-900 border border-zinc-800 hover:border-emerald-500/40 hover:text-emerald-400 cursor-pointer transition-all"
                  >
                    Rust Systems Lecture video (840 MB)
                  </button>
                  <button
                    onClick={() => seedDemoDownload("dataset")}
                    className="px-2.5 py-1 text-xs font-sans rounded bg-zinc-900 border border-zinc-800 hover:border-emerald-500/40 hover:text-emerald-400 cursor-pointer transition-all"
                  >
                    SQLite Reference bundle (285 MB)
                  </button>
                </div>
              </div>

              {/* URL Input */}
              <div>
                <label className="block text-[10px] font-mono text-zinc-500 uppercase mb-1">Target Resource URL</label>
                <input
                  type="text"
                  value={inputUrl}
                  onChange={(e) => handleUrlChange(e.target.value)}
                  placeholder="https://example.com/file.zip"
                  className="w-full bg-zinc-900 border border-zinc-800 rounded px-3 py-2 text-xs font-mono text-zinc-200 placeholder-zinc-600 focus:outline-hidden focus:border-emerald-500 transition-colors"
                />
              </div>

              {/* Crawl Meta results */}
              {isDetecting && (
                <div className="p-3 bg-zinc-900 border border-zinc-850 rounded flex items-center gap-2 font-mono text-xs text-zinc-400">
                  <RefreshCw className="w-4 h-4 text-emerald-400 animate-spin" />
                  Requesting Range headers via Express crawler...
                </div>
              )}

              {detectedMeta && (
                <div className="p-4 bg-zinc-900/40 border border-zinc-850 rounded-lg grid grid-cols-2 gap-4 text-xs font-sans">
                  <div>
                    <span className="block text-[10px] font-mono text-zinc-500 uppercase">Local Filename</span>
                    <input
                      type="text"
                      value={detectedMeta.name}
                      onChange={(e) => setDetectedMeta((p: any) => ({ ...p, name: e.target.value }))}
                      className="w-full bg-zinc-950 border border-zinc-800 rounded px-2 py-1 mt-1 text-xs text-zinc-300 font-sans"
                    />
                  </div>
                  <div>
                    <span className="block text-[10px] font-mono text-zinc-500 uppercase">Allocated Size</span>
                    <span className="block mt-1.5 text-zinc-300 font-mono font-semibold">
                      {formatSize(detectedMeta.size)} ({detectedMeta.size.toLocaleString()} Bytes)
                    </span>
                  </div>
                  <div>
                    <span className="block text-[10px] font-mono text-zinc-500 uppercase">Category Pack</span>
                    <span className="block mt-1.5 capitalize text-zinc-300 flex items-center gap-1">
                      {getCategoryIcon(detectedMeta.category)} {detectedMeta.category}
                    </span>
                  </div>
                  <div>
                    <span className="block text-[10px] font-mono text-zinc-500 uppercase">Range requests support</span>
                    <span className="block mt-1.5 font-bold text-emerald-400">
                      {detectedMeta.supportsRange ? "✓ SUPPORTED (Parallel slicing enabled)" : "✗ UNSUPPORTED (Slower single-thread fallback)"}
                    </span>
                  </div>
                </div>
              )}

              {/* Extra Parameters */}
              <div className="grid grid-cols-2 gap-4">
                <div>
                  <label className="block text-[10px] font-mono text-zinc-500 uppercase mb-1">Worker Segment threads</label>
                  <select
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
                  <label className="block text-[10px] font-mono text-zinc-500 uppercase mb-1">Queue priority level</label>
                  <select
                    value={priority}
                    onChange={(e: any) => setPriority(e.target.value)}
                    className="w-full bg-zinc-900 border border-zinc-800 rounded px-2.5 py-1.5 text-xs text-zinc-300 focus:outline-hidden"
                  >
                    <option value="low">Low Priority (Idle queue)</option>
                    <option value="medium">Medium Priority (Standard)</option>
                    <option value="high">High Priority (Bypasses active queues)</option>
                  </select>
                </div>
              </div>

              {/* Simulate vs Real Toggle */}
              <div className="bg-zinc-900/40 p-3 rounded-lg border border-zinc-850 flex items-center justify-between">
                <div>
                  <span className="block text-xs font-semibold text-zinc-300">Run Simulator Multi-Thread Animation</span>
                  <span className="block text-[10px] text-zinc-500 mt-0.5">Recommended inside development iFrame for beautiful, high-fidelity visual demonstration.</span>
                </div>
                <button
                  type="button"
                  onClick={() => setIsSimulated(!isSimulated)}
                  className={`relative inline-flex h-5 w-10 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors duration-200 focus:outline-hidden ${
                    isSimulated ? "bg-emerald-500" : "bg-zinc-800"
                  }`}
                >
                  <span
                    className={`pointer-events-none inline-block h-4 w-4 transform rounded-full bg-zinc-950 shadow-lg ring-0 transition duration-200 ${
                      isSimulated ? "translate-x-5" : "translate-x-0"
                    }`}
                  />
                </button>
              </div>
            </div>

            <div className="flex justify-end gap-2 mt-6 pt-4 border-t border-zinc-900">
              <button
                onClick={() => setShowAddModal(false)}
                className="px-4 py-2 bg-zinc-900 hover:bg-zinc-850 text-zinc-400 hover:text-zinc-200 rounded text-xs font-sans font-medium cursor-pointer transition-colors"
              >
                Cancel
              </button>
              <button
                onClick={handleCreateDownload}
                disabled={!inputUrl || !detectedMeta}
                className="px-4 py-2 bg-emerald-500 hover:bg-emerald-400 text-zinc-950 font-sans font-semibold rounded text-xs flex items-center gap-1 cursor-pointer disabled:opacity-40"
              >
                <Plus className="w-4 h-4 text-zinc-950 font-bold" /> Start Download
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
