import React, { useState } from "react";
import { Clock, Calendar, Shield, Save, Play, Square, Bell, VolumeX, Check } from "lucide-react";

interface ScheduleConfig {
  enabled: boolean;
  startTime: string;
  endTime: string;
  days: string[];
  postDownloadAction: "none" | "shutdown" | "suspend" | "script";
  customScriptPath: string;
  speedCapEnabled: boolean;
  speedCapMB: number;
}

export function AIScheduler() {
  const [config, setConfig] = useState<ScheduleConfig>({
    enabled: false,
    startTime: "02:00",
    endTime: "06:00",
    days: ["Mon", "Tue", "Wed", "Thu", "Fri"],
    postDownloadAction: "none",
    customScriptPath: "/home/user/scripts/after_bystro.sh",
    speedCapEnabled: false,
    speedCapMB: 5,
  });

  const [saved, setSaved] = useState(false);

  const toggleDay = (day: string) => {
    setConfig((prev) => {
      const days = prev.days.includes(day)
        ? prev.days.filter((d) => d !== day)
        : [...prev.days, day];
      return { ...prev, days };
    });
  };

  const saveConfig = (e: React.FormEvent) => {
    e.preventDefault();
    setSaved(true);
    setTimeout(() => setSaved(false), 2000);
  };

  const allDays = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

  return (
    <div className="bg-zinc-950 border border-zinc-800 rounded-lg p-6" id="scheduler-container">
      <div className="flex items-center justify-between border-b border-zinc-800 pb-4 mb-6">
        <div>
          <h2 className="text-lg font-sans font-semibold text-zinc-100 flex items-center gap-2">
            <Clock className="w-5 h-5 text-emerald-400" />
            Download Automation & Off-Peak Scheduler
          </h2>
          <p className="text-xs text-zinc-400 mt-1">
            Automate download start times, configure Linux power triggers, and enforce smart bandwidth calendars
          </p>
        </div>
        <div className="flex items-center gap-2">
          <span
            className={`w-2.5 h-2.5 rounded-full ${config.enabled ? "bg-emerald-500 animate-pulse" : "bg-zinc-700"}`}
          />
          <span className="text-xs font-mono text-zinc-400">
            Scheduler Status: {config.enabled ? "ACTIVE" : "DISABLED"}
          </span>
        </div>
      </div>

      <form onSubmit={saveConfig} className="grid grid-cols-1 lg:grid-cols-2 gap-6">
        {/* Left Column: Time & Calendar */}
        <div className="space-y-5">
          <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850">
            <div className="flex items-center justify-between mb-4">
              <label className="text-sm font-sans font-medium text-zinc-200 flex items-center gap-2">
                <Calendar className="w-4 h-4 text-emerald-400" /> Enable Automation Schedule
              </label>
              <button
                type="button"
                onClick={() => setConfig((p) => ({ ...p, enabled: !p.enabled }))}
                className={`relative inline-flex h-5 w-10 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors duration-200 focus:outline-hidden ${
                  config.enabled ? "bg-emerald-500" : "bg-zinc-800"
                }`}
              >
                <span
                  className={`pointer-events-none inline-block h-4 w-4 transform rounded-full bg-zinc-950 shadow-lg ring-0 transition duration-200 ${
                    config.enabled ? "translate-x-5" : "translate-x-0"
                  }`}
                />
              </button>
            </div>

            <div className="grid grid-cols-2 gap-4 mt-3">
              <div>
                <label className="block text-[10px] font-mono text-zinc-500 uppercase mb-1">Start Hour</label>
                <div className="relative">
                  <input
                    type="time"
                    value={config.startTime}
                    onChange={(e) => setConfig((p) => ({ ...p, startTime: e.target.value }))}
                    disabled={!config.enabled}
                    className="w-full bg-zinc-950 border border-zinc-800 rounded px-3 py-1.5 text-xs font-mono text-zinc-200 focus:outline-hidden focus:border-emerald-500 disabled:opacity-50"
                  />
                </div>
              </div>
              <div>
                <label className="block text-[10px] font-mono text-zinc-500 uppercase mb-1">End Hour</label>
                <div className="relative">
                  <input
                    type="time"
                    value={config.endTime}
                    onChange={(e) => setConfig((p) => ({ ...p, endTime: e.target.value }))}
                    disabled={!config.enabled}
                    className="w-full bg-zinc-950 border border-zinc-800 rounded px-3 py-1.5 text-xs font-mono text-zinc-200 focus:outline-hidden focus:border-emerald-500 disabled:opacity-50"
                  />
                </div>
              </div>
            </div>
          </div>

          <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850">
            <label className="block text-xs font-mono text-zinc-400 uppercase mb-3">Target Days Profile</label>
            <div className="flex flex-wrap gap-1.5">
              {allDays.map((day) => {
                const isActive = config.days.includes(day);
                return (
                  <button
                    key={day}
                    type="button"
                    onClick={() => toggleDay(day)}
                    disabled={!config.enabled}
                    className={`px-3 py-1.5 rounded text-xs font-mono border transition-all duration-150 ${
                      isActive && config.enabled
                        ? "bg-emerald-500/10 text-emerald-400 border-emerald-500/30 font-semibold"
                        : "bg-zinc-900 border-zinc-800 text-zinc-500 hover:text-zinc-300"
                    }`}
                  >
                    {day}
                  </button>
                );
              })}
            </div>
          </div>
        </div>

        {/* Right Column: Post Actions & Bandwidth Capping */}
        <div className="space-y-5">
          <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850">
            <h3 className="text-xs font-mono text-zinc-400 uppercase mb-3 flex items-center gap-1.5">
              <Shield className="w-3.5 h-3.5 text-emerald-400" /> Post-Completion Triggers (Linux native)
            </h3>
            <div className="space-y-2.5">
              <label className="flex items-center gap-2 text-xs text-zinc-300 cursor-pointer">
                <input
                  type="radio"
                  name="action"
                  checked={config.postDownloadAction === "none"}
                  onChange={() => setConfig((p) => ({ ...p, postDownloadAction: "none" }))}
                  disabled={!config.enabled}
                  className="accent-emerald-500"
                />
                No action (Keep application running)
              </label>
              <label className="flex items-center gap-2 text-xs text-zinc-300 cursor-pointer">
                <input
                  type="radio"
                  name="action"
                  checked={config.postDownloadAction === "shutdown"}
                  onChange={() => setConfig((p) => ({ ...p, postDownloadAction: "shutdown" }))}
                  disabled={!config.enabled}
                  className="accent-emerald-500"
                />
                Shutdown computer (<code className="text-[10px] text-zinc-400 font-mono">systemctl poweroff</code>)
              </label>
              <label className="flex items-center gap-2 text-xs text-zinc-300 cursor-pointer">
                <input
                  type="radio"
                  name="action"
                  checked={config.postDownloadAction === "suspend"}
                  onChange={() => setConfig((p) => ({ ...p, postDownloadAction: "suspend" }))}
                  disabled={!config.enabled}
                  className="accent-emerald-500"
                />
                Suspend computer (<code className="text-[10px] text-zinc-400 font-mono">systemctl suspend</code>)
              </label>
              <label className="flex items-center gap-2 text-xs text-zinc-300 cursor-pointer">
                <input
                  type="radio"
                  name="action"
                  checked={config.postDownloadAction === "script"}
                  onChange={() => setConfig((p) => ({ ...p, postDownloadAction: "script" }))}
                  disabled={!config.enabled}
                  className="accent-emerald-500"
                />
                Execute custom bash script
              </label>

              {config.postDownloadAction === "script" && (
                <div className="mt-2.5">
                  <label className="block text-[10px] font-mono text-zinc-500 uppercase mb-1">Shell Script Path</label>
                  <input
                    type="text"
                    value={config.customScriptPath}
                    onChange={(e) => setConfig((p) => ({ ...p, customScriptPath: e.target.value }))}
                    disabled={!config.enabled}
                    className="w-full bg-zinc-950 border border-zinc-800 rounded px-3 py-1.5 text-xs font-mono text-zinc-300 focus:outline-hidden focus:border-emerald-500 disabled:opacity-50"
                  />
                </div>
              )}
            </div>
          </div>

          <div className="bg-zinc-900/40 p-4 rounded-lg border border-zinc-850">
            <div className="flex items-center justify-between mb-3">
              <label className="text-xs font-mono text-zinc-400 uppercase">Speed Limit Override</label>
              <button
                type="button"
                onClick={() => setConfig((p) => ({ ...p, speedCapEnabled: !p.speedCapEnabled }))}
                className={`relative inline-flex h-4 w-8 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors duration-200 focus:outline-hidden ${
                  config.speedCapEnabled ? "bg-emerald-500" : "bg-zinc-800"
                }`}
              >
                <span
                  className={`pointer-events-none inline-block h-3 w-3 transform rounded-full bg-zinc-950 shadow-lg ring-0 transition duration-200 ${
                    config.speedCapEnabled ? "translate-x-4" : "translate-x-0"
                  }`}
                />
              </button>
            </div>

            <div className="flex items-center gap-3">
              <input
                type="range"
                min="1"
                max="50"
                value={config.speedCapMB}
                onChange={(e) => setConfig((p) => ({ ...p, speedCapMB: parseInt(e.target.value, 10) }))}
                disabled={!config.speedCapEnabled || !config.enabled}
                className="flex-1 accent-emerald-500 disabled:opacity-30"
              />
              <span className="text-xs font-mono text-zinc-300 shrink-0 bg-zinc-900 border border-zinc-800 px-2 py-1 rounded min-w-16 text-center">
                {config.speedCapEnabled && config.enabled ? `${config.speedCapMB} MB/s` : "Off"}
              </span>
            </div>
          </div>
        </div>

        {/* Action Button footer */}
        <div className="lg:col-span-2 border-t border-zinc-850 pt-4 flex justify-between items-center">
          <div className="flex items-center gap-1.5 text-[11px] font-mono text-zinc-500">
            <Bell className="w-3.5 h-3.5" />
            <span>Schedules enforce independent of browser view focus.</span>
          </div>
          <button
            type="submit"
            className="bg-emerald-500 text-zinc-950 font-sans font-medium text-xs px-4 py-2 rounded flex items-center gap-1.5 hover:bg-emerald-400 active:scale-95 transition-all cursor-pointer"
          >
            {saved ? <Check className="w-3.5 h-3.5" /> : <Save className="w-3.5 h-3.5" />}
            {saved ? "Schedule Saved!" : "Save Schedule config"}
          </button>
        </div>
      </form>
    </div>
  );
}
