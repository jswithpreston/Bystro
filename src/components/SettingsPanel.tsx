import React, { useState, useEffect } from "react";
import { AppSettings, DownloadItem } from "../types";
import { Settings, FolderOpen, Database, RefreshCw, Check, Save, Zap, AlertTriangle, Play } from "lucide-react";

interface SettingsPanelProps {
  settings: AppSettings;
  onSaveSettings: (newSettings: AppSettings) => void;
  downloads: DownloadItem[];
  logs: string[];
  onClearCompleted: () => void;
}

export function SettingsPanel({
  settings,
  onSaveSettings,
  downloads,
  logs,
  onClearCompleted,
}: SettingsPanelProps) {
  const [localSettings, setLocalSettings] = useState<AppSettings>({ ...settings });
  // keep the form in step with settings loaded or changed elsewhere
  useEffect(() => {
    setLocalSettings({ ...settings });
  }, [settings]);
  const [activeSubTab, setActiveSubTab] = useState<"general" | "sqlite">("general");
  const [saveStatus, setSaveStatus] = useState(false);
  const [sqlQuery, setSqlQuery] = useState("SELECT * FROM downloads ORDER BY created_at DESC;");
  const [sqlResults, setSqlResults] = useState<any[]>([]);
  const [sqlError, setSqlError] = useState<string | null>(null);

  const handleSave = (e: React.FormEvent) => {
    e.preventDefault();
    onSaveSettings(localSettings);
    setSaveStatus(true);
    setTimeout(() => setSaveStatus(false), 2000);
  };

  const handleRunSQL = () => {
    setSqlError(null);
    const query = sqlQuery.trim().toLowerCase();

    if (!query) {
      setSqlResults([]);
      return;
    }

    try {
      if (query.includes("select * from downloads") || query.includes("select * from downloads;")) {
        setSqlResults(
          downloads.map((d) => ({
            id: d.id,
            name: d.name.substring(0, 20) + (d.name.length > 20 ? "..." : ""),
            url: d.url.substring(0, 20) + "...",
            total_size: d.size,
            status: d.status,
            priority: d.priority,
            category: d.category,
          }))
        );
      } else if (query.includes("select * from segments") || query.includes("select * from segments;")) {
        // Return first download's segments as flat rows
        if (downloads.length > 0) {
          const first = downloads[0];
          setSqlResults(
            first.segments.map((seg) => ({
              download_id: first.id,
              segment_id: seg.id,
              start_byte: seg.start,
              end_byte: seg.end,
              downloaded: seg.downloaded,
              status: seg.status,
            }))
          );
        } else {
          setSqlResults([{ info: "No segment rows in SQLite database index." }]);
        }
      } else if (query.includes("select * from settings") || query.includes("select * from settings;")) {
        setSqlResults(
          Object.entries(settings).map(([k, v]) => ({
            key: k,
            value: typeof v === "object" ? JSON.stringify(v) : String(v),
          }))
        );
      } else {
        setSqlError("SQL Error: SQLite index table not found. Allowed queries: 'SELECT * FROM downloads', 'SELECT * FROM segments', or 'SELECT * FROM settings'.");
      }
    } catch (err: any) {
      setSqlError("SQL Syntax Error: " + err.message);
    }
  };

  return (
    <div className="bg-zinc-950 border border-zinc-800 rounded-lg p-6" id="settings-container">
      {/* Header and subtabs */}
      <div className="flex flex-col md:flex-row items-start md:items-center justify-between border-b border-zinc-800 pb-4 mb-6 gap-4">
        <div>
          <h2 className="text-lg font-sans font-semibold text-zinc-100 flex items-center gap-2">
            <Settings className="w-5 h-5 text-emerald-400" />
            Bystro Preferences & Core Engine Settings
          </h2>
          <p className="text-xs text-zinc-400 mt-1">
            Configure system limits, folder structures, TCP options, and audit the SQLite metadata index
          </p>
        </div>
        <div className="flex bg-zinc-900 rounded p-1 border border-zinc-800 shrink-0">
          <button
            onClick={() => setActiveSubTab("general")}
            className={`px-3 py-1 text-xs font-mono rounded transition-colors ${
              activeSubTab === "general" ? "bg-emerald-500/20 text-emerald-400 border border-emerald-500/30" : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            General & Engine
          </button>
          <button
            onClick={() => {
              setActiveSubTab("sqlite");
              handleRunSQL();
            }}
            className={`px-3 py-1 text-xs font-mono rounded transition-colors ${
              activeSubTab === "sqlite" ? "bg-emerald-500/20 text-emerald-400 border border-emerald-500/30" : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            SQLite Console
          </button>
        </div>
      </div>

      {activeSubTab === "general" ? (
        <form onSubmit={handleSave} className="space-y-6">
          <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
            {/* Left Column */}
            <div className="space-y-5">
              <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850">
                <h3 className="text-xs font-mono text-zinc-400 uppercase mb-4 flex items-center gap-1.5">
                  <Zap className="w-3.5 h-3.5 text-emerald-400" /> Connection Optimization
                </h3>

                <div className="space-y-4">
                  <div>
                    <label className="block text-xs font-sans font-medium text-zinc-300 mb-1.5">
                      Max Connections per Server (Threads)
                    </label>
                    <select
                      value={localSettings.maxConnections}
                      onChange={(e) =>
                        setLocalSettings((p) => ({ ...p, maxConnections: parseInt(e.target.value, 10) }))
                      }
                      className="w-full bg-zinc-950 border border-zinc-800 rounded px-3 py-2 text-xs font-sans text-zinc-300 focus:outline-hidden focus:border-emerald-500"
                    >
                      <option value="4">4 connections (Lightweight)</option>
                      <option value="8">8 connections (Recommended)</option>
                      <option value="16">16 connections (High Performance)</option>
                      <option value="24">24 connections (Extreme Accelerator)</option>
                      <option value="32">32 connections (Linux Power User Limit)</option>
                    </select>
                    <p className="text-[10px] text-zinc-500 mt-1">
                      More threads download files faster but require more server range capacity.
                    </p>
                  </div>

                  <div>
                    <label className="flex items-center justify-between text-xs font-sans font-medium text-zinc-300 cursor-pointer">
                      <span>Dynamic TCP Window Optimization</span>
                      <button
                        type="button"
                        onClick={() =>
                          setLocalSettings((p) => ({ ...p, tcpOptimization: !p.tcpOptimization }))
                        }
                        className={`relative inline-flex h-4 w-8 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors duration-200 focus:outline-hidden ${
                          localSettings.tcpOptimization ? "bg-emerald-500" : "bg-zinc-800"
                        }`}
                      >
                        <span
                          className={`pointer-events-none inline-block h-3 w-3 transform rounded-full bg-zinc-950 shadow-lg ring-0 transition duration-200 ${
                            localSettings.tcpOptimization ? "translate-x-4" : "translate-x-0"
                          }`}
                        />
                      </button>
                    </label>
                    <p className="text-[10px] text-zinc-500 mt-1">
                      Adjusts TCP buffer sizes dynamically in response to bandwidth jitter.
                    </p>
                  </div>
                </div>
              </div>

              <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850">
                <h3 className="text-xs font-mono text-zinc-400 uppercase mb-4 flex items-center gap-1.5">
                  <FolderOpen className="w-3.5 h-3.5 text-emerald-400" /> Directory Structure
                </h3>

                <div>
                  <label className="block text-xs font-sans font-medium text-zinc-300 mb-1.5">
                    Default Save Directory
                  </label>
                  <div className="flex gap-2">
                    <input
                      type="text"
                      value={localSettings.saveDirectory}
                      onChange={(e) => setLocalSettings((p) => ({ ...p, saveDirectory: e.target.value }))}
                      className="flex-1 bg-zinc-950 border border-zinc-800 rounded px-3 py-1.5 text-xs font-mono text-zinc-300 focus:outline-hidden focus:border-emerald-500"
                    />
                    <button
                      type="button"
                      className="bg-zinc-900 border border-zinc-800 hover:bg-zinc-800 text-zinc-300 px-3 rounded text-xs"
                    >
                      Browse
                    </button>
                  </div>
                  <p className="text-[10px] text-zinc-500 mt-1">
                    Bystro creates subdirectories automatically: /Videos, /Documents, etc.
                  </p>
                </div>
              </div>
            </div>

            {/* Right Column */}
            <div className="space-y-5">
              <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850">
                <h3 className="text-xs font-mono text-zinc-400 uppercase mb-4 flex items-center gap-1.5">
                  <Database className="w-3.5 h-3.5 text-emerald-400" /> Index & Task Cleanup
                </h3>

                <div className="space-y-3">
                  <p className="text-xs text-zinc-400 leading-relaxed">
                    Optimize disk capacity by removing cached segments, download logs, and completed metadata records.
                  </p>
                  <div className="flex flex-col sm:flex-row gap-2.5 pt-2">
                    <button
                      type="button"
                      onClick={onClearCompleted}
                      className="flex-1 bg-zinc-900 border border-zinc-800 hover:bg-zinc-800 hover:text-zinc-100 text-zinc-300 py-1.5 rounded text-xs font-medium cursor-pointer transition-colors"
                    >
                      Clear Completed List
                    </button>
                  </div>
                </div>
              </div>

              <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850">
                <h3 className="text-xs font-mono text-zinc-400 uppercase mb-3">Clipboard Triggers</h3>
                <label className="flex items-center justify-between text-xs font-sans font-medium text-zinc-300 cursor-pointer">
                  <span>Monitor Clipboard for links</span>
                  <button
                    type="button"
                    onClick={() =>
                      setLocalSettings((p) => ({ ...p, clipboardMonitoring: !p.clipboardMonitoring }))
                    }
                    className={`relative inline-flex h-4 w-8 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors duration-200 focus:outline-hidden ${
                      localSettings.clipboardMonitoring ? "bg-emerald-500" : "bg-zinc-800"
                    }`}
                  >
                    <span
                      className={`pointer-events-none inline-block h-3 w-3 transform rounded-full bg-zinc-950 shadow-lg ring-0 transition duration-200 ${
                        localSettings.clipboardMonitoring ? "translate-x-4" : "translate-x-0"
                      }`}
                    />
                  </button>
                </label>
                <p className="text-[10px] text-zinc-500 mt-1">
                  Alerts you dynamically if URLs copied contain executable or video file suffixes.
                </p>
              </div>
            </div>
          </div>

          <div className="border-t border-zinc-850 pt-4 flex justify-end">
            <button
              type="submit"
              className="bg-emerald-500 text-zinc-950 font-sans font-medium text-xs px-4 py-2 rounded flex items-center gap-1.5 hover:bg-emerald-400 active:scale-95 transition-all cursor-pointer"
            >
              {saveStatus ? <Check className="w-3.5 h-3.5" /> : <Save className="w-3.5 h-3.5" />}
              {saveStatus ? "Settings Saved!" : "Save Engine Prefs"}
            </button>
          </div>
        </form>
      ) : (
        /* SQLite Tab */
        <div className="space-y-4 font-sans">
          <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850">
            <div className="flex items-center gap-1.5 text-xs text-amber-400 font-mono mb-2">
              <AlertTriangle className="w-4 h-4 text-amber-500 shrink-0" />
              <span>SQLite Developer Interface. Be mindful: manual edits affect active segment indices!</span>
            </div>
            <p className="text-xs text-zinc-400 leading-normal">
              Bystro runs a native SQLite database on your Linux desktop to track state. Run DQL statements below to inspect tables: <code className="text-zinc-200">downloads</code>, <code className="text-zinc-200">segments</code>, or <code className="text-zinc-200">settings</code>.
            </p>
          </div>

          {/* SQL Command input */}
          <div className="flex gap-2">
            <input
              type="text"
              value={sqlQuery}
              onChange={(e) => setSqlQuery(e.target.value)}
              placeholder="SELECT * FROM downloads;"
              className="flex-1 bg-zinc-950 border border-zinc-850 rounded px-3 py-2 text-xs font-mono text-zinc-200 focus:outline-hidden focus:border-emerald-500 placeholder-zinc-700"
            />
            <button
              onClick={handleRunSQL}
              className="bg-emerald-500 text-zinc-950 font-mono text-xs px-4 rounded flex items-center gap-1 hover:bg-emerald-400 cursor-pointer"
            >
              <Play className="w-3.5 h-3.5 fill-current" /> Run Query
            </button>
          </div>

          {/* SQL Error */}
          {sqlError && (
            <div className="p-3 bg-rose-500/10 border border-rose-500/20 text-rose-400 font-mono text-xs rounded">
              {sqlError}
            </div>
          )}

          {/* SQL Results */}
          <div>
            <h4 className="text-xs font-mono text-zinc-500 mb-2">Query output:</h4>
            <div className="bg-zinc-950 border border-zinc-850 rounded overflow-x-auto max-h-64 custom-scrollbar select-text">
              {sqlResults.length > 0 ? (
                <table className="w-full text-left font-mono text-xs text-zinc-300">
                  <thead className="bg-zinc-900 border-b border-zinc-800 text-[10px] text-zinc-500 uppercase">
                    <tr>
                      {Object.keys(sqlResults[0]).map((key) => (
                        <th key={key} className="px-4 py-2.5 font-bold">
                          {key}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-zinc-900">
                    {sqlResults.map((row, rIdx) => (
                      <tr key={rIdx} className="hover:bg-zinc-900/30">
                        {Object.values(row).map((val: any, cIdx) => (
                          <td key={cIdx} className="px-4 py-2 text-zinc-300 truncate max-w-xs">
                            {String(val)}
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              ) : (
                <div className="p-8 text-center text-zinc-600 font-mono text-xs">
                  No records matching statement or table is empty.
                </div>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
