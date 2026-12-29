import React, { useState, useEffect } from "react";
import { AppSettings } from "../types";
import { open } from "@tauri-apps/plugin-dialog";
import { Settings, FolderOpen, Database, Check, Save, Zap } from "lucide-react";

interface SettingsPanelProps {
  settings: AppSettings;
  onSaveSettings: (newSettings: AppSettings) => void;
  onClearCompleted: () => void;
  onError?: (err: unknown) => void;
}

export function SettingsPanel({
  settings,
  onSaveSettings,
  onClearCompleted,
  onError,
}: SettingsPanelProps) {
  const [localSettings, setLocalSettings] = useState<AppSettings>({ ...settings });
  // keep the form in step with settings loaded or changed elsewhere
  useEffect(() => {
    setLocalSettings({ ...settings });
    setSimDraft(null);
    setLimitDraft(null);
  }, [settings]);
  const [limitUnit, setLimitUnit] = useState<"KiB" | "MiB">("MiB");
  const limitUnitBytes = limitUnit === "KiB" ? 1024 : 1024 * 1024;
  // show the stored byte limit in a whole number of the chosen unit (0 = unlimited)
  const limitValue = localSettings.globalSpeedLimit / limitUnitBytes;
  // text drafts let the user clear a field and retype; null = show the committed value
  const [simDraft, setSimDraft] = useState<string | null>(null);
  const [limitDraft, setLimitDraft] = useState<string | null>(null);

  const pickFolder = async () => {
    try {
      const chosen = await open({
        directory: true,
        defaultPath: localSettings.saveDirectory || undefined,
      });
      if (typeof chosen === "string") {
        setLocalSettings((p) => ({ ...p, saveDirectory: chosen }));
      }
    } catch (err) {
      onError?.(err);
    }
  };

  const [saveStatus, setSaveStatus] = useState(false);

  const handleSave = (e: React.FormEvent) => {
    e.preventDefault();
    onSaveSettings(localSettings);
    setSaveStatus(true);
    setTimeout(() => setSaveStatus(false), 2000);
  };

  return (
    <div className="bg-zinc-950 border border-zinc-800 rounded-lg p-6" id="settings-container">
      <div className="border-b border-zinc-800 pb-4 mb-6">
        <h2 className="text-lg font-sans font-semibold text-zinc-100 flex items-center gap-2">
          <Settings className="w-5 h-5 text-emerald-400" />
          Settings
        </h2>
        <p className="text-xs text-zinc-400 mt-1">Connection limits, save location and cleanup</p>
      </div>

      <form onSubmit={handleSave} className="space-y-6">
        <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
          <div className="space-y-5">
            <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850">
              <h3 className="text-xs font-mono text-zinc-400 uppercase mb-4 flex items-center gap-1.5">
                <Zap className="w-3.5 h-3.5 text-emerald-400" /> Connections
              </h3>
              <label
                htmlFor="max-connections"
                className="block text-xs font-sans font-medium text-zinc-300 mb-1.5"
              >
                Max connections per download
              </label>
              <select
                id="max-connections"
                value={localSettings.maxConnections}
                onChange={(e) =>
                  setLocalSettings((p) => ({ ...p, maxConnections: parseInt(e.target.value, 10) }))
                }
                className="w-full bg-zinc-950 border border-zinc-800 rounded px-3 py-2 text-xs font-sans text-zinc-300 focus:outline-hidden focus:border-emerald-500"
              >
                <option value="4">4 connections</option>
                <option value="8">8 connections</option>
                <option value="16">16 connections</option>
                <option value="24">24 connections</option>
                <option value="32">32 connections (maximum)</option>
              </select>
              <p className="text-[10px] text-zinc-500 mt-1">
                More connections can be faster, but not every server allows them.
              </p>
            </div>

            <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850">
              <label
                htmlFor="max-simultaneous"
                className="block text-xs font-sans font-medium text-zinc-300 mb-1.5"
              >
                Simultaneous downloads
              </label>
              <input
                id="max-simultaneous"
                onBlur={() => setSimDraft(null)}
                type="number"
                min={1}
                max={16}
                value={simDraft ?? localSettings.maxSimultaneousDownloads ?? 3}
                onChange={(e) => {
                  setSimDraft(e.target.value);
                  const n = parseInt(e.target.value, 10);
                  if (Number.isNaN(n)) return;
                  setLocalSettings((p) => ({
                    ...p,
                    maxSimultaneousDownloads: Math.min(16, Math.max(1, n)),
                  }));
                }}
                className="w-full bg-zinc-950 border border-zinc-800 rounded px-3 py-1.5 text-xs font-mono text-zinc-300 focus:outline-hidden focus:border-emerald-500"
              />
              <p className="text-[10px] text-zinc-500 mt-1">
                1 to 16. Extra downloads wait in the queue.
              </p>

              <label
                htmlFor="speed-limit"
                className="block text-xs font-sans font-medium text-zinc-300 mt-4 mb-1.5"
              >
                Speed limit
              </label>
              <div className="flex gap-2">
                <input
                  id="speed-limit"
                  onBlur={() => setLimitDraft(null)}
                  type="number"
                  min={0}
                  step="any"
                  value={limitDraft ?? limitValue}
                  onChange={(e) => {
                    setLimitDraft(e.target.value);
                    const n = parseFloat(e.target.value);
                    if (Number.isNaN(n) || n < 0) return;
                    setLocalSettings((p) => ({
                      ...p,
                      globalSpeedLimit: Math.round(n * limitUnitBytes),
                    }));
                  }}
                  className="w-full bg-zinc-950 border border-zinc-800 rounded px-3 py-1.5 text-xs font-mono text-zinc-300 focus:outline-hidden focus:border-emerald-500"
                />
                <select
                  aria-label="Speed limit unit"
                  value={limitUnit}
                  onChange={(e) => {
                    setLimitUnit(e.target.value as "KiB" | "MiB");
                    setLimitDraft(null);
                  }}
                  className="bg-zinc-950 border border-zinc-800 rounded px-2 text-xs text-zinc-300"
                >
                  <option value="KiB">KiB/s</option>
                  <option value="MiB">MiB/s</option>
                </select>
              </div>
              <p className="text-[10px] text-zinc-500 mt-1">0 = unlimited.</p>
            </div>

            <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850">
              <h3 className="text-xs font-mono text-zinc-400 uppercase mb-4 flex items-center gap-1.5">
                <FolderOpen className="w-3.5 h-3.5 text-emerald-400" /> Save location
              </h3>
              <label
                htmlFor="save-dir"
                className="block text-xs font-sans font-medium text-zinc-300 mb-1.5"
              >
                Default save directory
              </label>
              <div className="flex gap-2">
                <input
                  id="save-dir"
                  type="text"
                  value={localSettings.saveDirectory}
                  onChange={(e) =>
                    setLocalSettings((p) => ({ ...p, saveDirectory: e.target.value }))
                  }
                  className="w-full bg-zinc-950 border border-zinc-800 rounded px-3 py-1.5 text-xs font-mono text-zinc-300 focus:outline-hidden focus:border-emerald-500"
                />
                <button
                  type="button"
                  onClick={pickFolder}
                  aria-label="Choose folder"
                  title="Choose folder"
                  className="px-2.5 bg-zinc-900 border border-zinc-800 hover:bg-zinc-800 rounded text-zinc-300 cursor-pointer"
                >
                  <FolderOpen className="w-4 h-4" aria-hidden="true" />
                </button>
              </div>
              <p className="text-[10px] text-zinc-500 mt-1">
                Must be an absolute path. Files are saved directly in this folder.
              </p>
            </div>
          </div>

          <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850 self-start">
            <h3 className="text-xs font-mono text-zinc-400 uppercase mb-4 flex items-center gap-1.5">
              <Database className="w-3.5 h-3.5 text-emerald-400" /> Download list
            </h3>
            <p className="text-xs text-zinc-400 leading-relaxed">
              Remove finished downloads from the list. The files on disk are not touched.
            </p>
            <button
              type="button"
              onClick={onClearCompleted}
              className="mt-3 w-full bg-zinc-900 border border-zinc-800 hover:bg-zinc-800 hover:text-zinc-100 text-zinc-300 py-1.5 rounded text-xs font-medium cursor-pointer transition-colors"
            >
              Clear completed list
            </button>
          </div>
        </div>

        <div className="border-t border-zinc-850 pt-4 flex justify-end">
          <button
            type="submit"
            className="bg-emerald-500 text-zinc-950 font-sans font-medium text-xs px-4 py-2 rounded flex items-center gap-1.5 hover:bg-emerald-400 active:scale-95 transition-all cursor-pointer"
          >
            {saveStatus ? <Check className="w-3.5 h-3.5" /> : <Save className="w-3.5 h-3.5" />}
            {saveStatus ? "Settings saved" : "Save settings"}
          </button>
        </div>
      </form>
    </div>
  );
}
