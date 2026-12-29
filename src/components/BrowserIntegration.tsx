import React, { useEffect, useState } from "react";
import { getRpcToken, getDaemonStatus } from "../api";
import type { DaemonStatus } from "../types";
import { Chrome, Shield, Radio, Check, RefreshCw, Layers, Copy } from "lucide-react";

export function BrowserIntegration() {
  const [copied, setCopied] = useState(false);
  const [daemon, setDaemon] = useState<DaemonStatus | null>(null);
  const [checking, setChecking] = useState(false);
  const [token, setToken] = useState("");

  useEffect(() => {
    getRpcToken()
      .then(setToken)
      .catch(() => setToken(""));
  }, []);

  const copyToken = () => {
    navigator.clipboard.writeText(token);
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };

  const refreshStatus = async () => {
    setChecking(true);
    try {
      setDaemon(await getDaemonStatus());
    } catch {
      setDaemon(null);
    } finally {
      setChecking(false);
    }
  };

  useEffect(() => {
    refreshStatus();
    const t = setInterval(refreshStatus, 5000);
    return () => clearInterval(t);
  }, []);

  const lastSeen = daemon?.lastExtensionSeen
    ? new Date(daemon.lastExtensionSeen * 1000).toLocaleString()
    : null;
  const statusLabel = !daemon
    ? "Daemon: unknown"
    : daemon.listening
      ? `Daemon: listening on 127.0.0.1:${daemon.port}`
      : "Daemon: not running";

  return (
    <div
      className="bg-zinc-950 border border-zinc-800 rounded-lg p-6"
      id="browser-integration-container"
    >
      <div className="flex flex-col md:flex-row items-start md:items-center justify-between border-b border-zinc-800 pb-4 mb-6 gap-4">
        <div>
          <h2 className="text-lg font-sans font-semibold text-zinc-100 flex items-center gap-2">
            <Chrome className="w-5 h-5 text-emerald-400" />
            Browser Extension & Web Integrations
          </h2>
          <p className="text-xs text-zinc-400 mt-1">
            Catch web downloads instantly and route them to Bystro via secure local transport
            protocols
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            onClick={refreshStatus}
            className="p-1.5 rounded border border-zinc-800 hover:bg-zinc-900 text-zinc-400 hover:text-zinc-200 transition-colors"
            title="Retest connection"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${checking ? "animate-spin" : ""}`} />
          </button>
          <div className="bg-zinc-900 border border-zinc-800 px-3 py-1 rounded flex items-center gap-2">
            <span
              className={`w-2 h-2 rounded-full ${
                daemon?.listening ? "bg-emerald-500 animate-pulse" : "bg-amber-500"
              }`}
            />
            <span className="text-xs font-mono text-zinc-300">{statusLabel}</span>
          </div>
        </div>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-3 gap-6">
        {/* Left Card: Port details and tokens */}
        <div className="lg:col-span-2 space-y-5">
          <div className="bg-zinc-900/30 p-5 rounded-lg border border-zinc-850">
            <h3 className="text-sm font-sans font-medium text-zinc-200 mb-2 flex items-center gap-1.5">
              <Shield className="w-4 h-4 text-emerald-400" /> Secure Local Communication Protocol
            </h3>
            <p className="text-xs text-zinc-400 leading-relaxed mb-4">
              To intercept web downloads safely, Bystro runs an integrated background daemon that
              communicates with your browser extension using structured, token-verified JSON-RPC
              messages over local loopback connections.
            </p>

            <div className="space-y-4 font-mono text-xs">
              <div className="bg-zinc-950 p-4 rounded border border-zinc-850 select-text">
                <p className="text-zinc-500">
                  # What the extension sends (cookies only if you enable them in its settings)
                </p>
                <p className="text-zinc-300 mt-2">
                  <span className="text-purple-400">POST</span> http://127.0.0.1:18442/
                </p>
                <p className="text-zinc-400 mt-1">Authorization: Bearer &lt;key below&gt;</p>
                <div className="text-zinc-400 mt-2 pl-4 space-y-1">
                  <p>{"{"}</p>
                  <p>
                    {" "}
                    <span className="text-emerald-400">"jsonrpc"</span>: "2.0",
                  </p>
                  <p>
                    {" "}
                    <span className="text-emerald-400">"method"</span>: "catch_download",
                  </p>
                  <p>
                    {" "}
                    <span className="text-emerald-400">"params"</span>: {"{"} "url":
                    "https://example.com/file.iso", "referrer": "...", "user_agent": "..." {"}"},
                  </p>
                  <p>
                    {" "}
                    <span className="text-emerald-400">"id"</span>: 1
                  </p>
                  <p>{"}"}</p>
                </div>
              </div>

              <div>
                <label className="block text-[10px] font-mono text-zinc-500 uppercase mb-1">
                  Extension Authentication Key
                </label>
                <div className="flex gap-2">
                  <input
                    type="text"
                    value={token}
                    placeholder="Loading pairing token..."
                    readOnly
                    className="flex-1 bg-zinc-950 border border-zinc-850 rounded px-3 py-1.5 font-mono text-xs text-zinc-400 focus:outline-hidden"
                  />
                  <button
                    onClick={copyToken}
                    className="bg-zinc-900 border border-zinc-800 text-zinc-300 hover:text-zinc-100 hover:bg-zinc-800 px-3 py-1.5 rounded text-xs flex items-center gap-1 cursor-pointer transition-colors"
                  >
                    {copied ? (
                      <Check className="w-3.5 h-3.5 text-emerald-400" />
                    ) : (
                      <Copy className="w-3.5 h-3.5" />
                    )}
                    {copied ? "Copied" : "Copy Token"}
                  </button>
                </div>
                <p className="text-[10px] text-zinc-500 mt-1">
                  Paste this key in the Extension Options screen to verify secure handshakes.
                </p>
              </div>
            </div>
          </div>

          <div className="p-4 bg-zinc-900/20 border border-zinc-850 rounded-lg font-sans">
            <h4 className="font-semibold text-xs text-zinc-200 mb-2 flex items-center gap-1.5">
              <Radio className="w-4 h-4 text-emerald-400" /> Extension connection
            </h4>
            {daemon?.bindError && (
              <p className="text-xs text-rose-400 leading-relaxed mb-2">{daemon.bindError}</p>
            )}
            <p className="text-xs text-zinc-400 leading-relaxed">
              {lastSeen
                ? `Last request from a paired extension: ${lastSeen}.`
                : "No paired extension has connected since Bystro started."}
            </p>
          </div>
        </div>

        {/* Right Card: Extension Store Links */}
        <div className="space-y-4">
          <div className="bg-zinc-900/40 p-5 rounded-lg border border-zinc-850 flex flex-col justify-between h-full">
            <div>
              <h3 className="text-xs font-mono text-zinc-400 uppercase mb-4 flex items-center gap-1.5">
                <Layers className="w-3.5 h-3.5 text-emerald-400" /> Browser Integrations
              </h3>
              <ol className="text-xs text-zinc-300 leading-relaxed space-y-2 list-decimal pl-4">
                <li>
                  Build the extension:{" "}
                  <code className="text-zinc-100">npm run build:extension</code>
                </li>
                <li>
                  Chrome, Edge, Brave: load{" "}
                  <code className="text-zinc-100">extension/dist/chrome</code> as an unpacked
                  extension.
                </li>
                <li>
                  Firefox: load{" "}
                  <code className="text-zinc-100">extension/dist/firefox/manifest.json</code> as a
                  temporary add-on.
                </li>
                <li>Open the extension's settings and paste the key from this page.</li>
              </ol>
            </div>

            <div className="mt-6 pt-4 border-t border-zinc-850">
              <span className="text-[10px] font-mono text-zinc-500 leading-normal block">
                Cookies are sent only if you turn that on in the extension, only to this app on your
                computer, and are never stored.
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
