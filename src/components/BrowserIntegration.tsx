import React, { useState } from "react";
import { Chrome, Shield, Radio, Key, Check, RefreshCw, Layers, Copy } from "lucide-react";

export function BrowserIntegration() {
  const [copied, setCopied] = useState(false);
  const [portStatus, setPortStatus] = useState<"listening" | "checking" | "error">("listening");
  const [token, setToken] = useState("bystro_sec_tok_841da928f09d84ea2c384");

  const copyToken = () => {
    navigator.clipboard.writeText(token);
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };

  const retestPort = () => {
    setPortStatus("checking");
    setTimeout(() => setPortStatus("listening"), 1000);
  };

  return (
    <div className="bg-zinc-950 border border-zinc-800 rounded-lg p-6" id="browser-integration-container">
      <div className="flex flex-col md:flex-row items-start md:items-center justify-between border-b border-zinc-800 pb-4 mb-6 gap-4">
        <div>
          <h2 className="text-lg font-sans font-semibold text-zinc-100 flex items-center gap-2">
            <Chrome className="w-5 h-5 text-emerald-400" />
            Browser Extension & Web Integrations
          </h2>
          <p className="text-xs text-zinc-400 mt-1">
            Catch web downloads instantly and route them to Bystro via secure local transport protocols
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            onClick={retestPort}
            className="p-1.5 rounded border border-zinc-800 hover:bg-zinc-900 text-zinc-400 hover:text-zinc-200 transition-colors"
            title="Retest connection"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${portStatus === "checking" ? "animate-spin" : ""}`} />
          </button>
          <div className="bg-zinc-900 border border-zinc-800 px-3 py-1 rounded flex items-center gap-2">
            <span
              className={`w-2 h-2 rounded-full ${
                portStatus === "listening" ? "bg-emerald-500 animate-pulse" : "bg-amber-500"
              }`}
            />
            <span className="text-xs font-mono text-zinc-300">Daemon: localhost:18442</span>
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
              To intercept web downloads safely, Bystro runs an integrated background daemon that communicates with your browser extension using structured, token-verified JSON-RPC messages over local loopback connections.
            </p>

            <div className="space-y-4 font-mono text-xs">
              <div className="bg-zinc-950 p-4 rounded border border-zinc-850 select-text">
                <p className="text-zinc-500"># Sample catching link payload from chrome-extension</p>
                <p className="text-zinc-300 mt-2">
                  <span className="text-purple-400">POST</span> http://localhost:18442/rpc
                </p>
                <div className="text-zinc-400 mt-2 pl-4 space-y-1">
                  <p>{"{"}</p>
                  <p>  <span className="text-emerald-400">"jsonrpc"</span>: "2.0",</p>
                  <p>  <span className="text-emerald-400">"method"</span>: "catch_download",</p>
                  <p>  <span className="text-emerald-400">"params"</span>: {"{"}</p>
                  <p>    <span className="text-emerald-400">"url"</span>: "https://releases.ubuntu.com/26.04/iso.zip",</p>
                  <p>    <span className="text-emerald-400">"cookie"</span>: "session_id=8ac19fa...",</p>
                  <p>    <span className="text-emerald-400">"token"</span>: "bystro_sec_tok_841da9..."</p>
                  <p>  {"}"},</p>
                  <p>  <span className="text-emerald-400">"id"</span>: 1</p>
                  <p>{"}"}</p>
                </div>
              </div>

              <div>
                <label className="block text-[10px] font-mono text-zinc-500 uppercase mb-1">Extension Authentication Key</label>
                <div className="flex gap-2">
                  <input
                    type="text"
                    value={token}
                    readOnly
                    className="flex-1 bg-zinc-950 border border-zinc-850 rounded px-3 py-1.5 font-mono text-xs text-zinc-400 focus:outline-hidden"
                  />
                  <button
                    onClick={copyToken}
                    className="bg-zinc-900 border border-zinc-800 text-zinc-300 hover:text-zinc-100 hover:bg-zinc-800 px-3 py-1.5 rounded text-xs flex items-center gap-1 cursor-pointer transition-colors"
                  >
                    {copied ? <Check className="w-3.5 h-3.5 text-emerald-400" /> : <Copy className="w-3.5 h-3.5" />}
                    {copied ? "Copied" : "Copy Token"}
                  </button>
                </div>
                <p className="text-[10px] text-zinc-500 mt-1">Paste this key in the Extension Options screen to verify secure handshakes.</p>
              </div>
            </div>
          </div>

          <div className="p-4 bg-zinc-900/20 border border-zinc-850 rounded-lg font-sans">
            <h4 className="font-semibold text-xs text-zinc-200 mb-2 flex items-center gap-1.5">
              <Radio className="w-4 h-4 text-emerald-400" /> Clipboard Monitoring
            </h4>
            <p className="text-xs text-zinc-400 leading-relaxed">
              When enabled in the Sidebar, Bystro monitors your clipboard for known download formats (e.g., `.dmg`, `.iso`, `.deb`, `.tar.gz`, `.mp4`). If a valid link matches, a sleek sliding notification asks if you want to accelerate the file immediately.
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
              <p className="text-xs text-zinc-300 leading-relaxed mb-5">
                Install Bystro integrations into Chrome-based or Firefox browsers to catch clicks automatically.
              </p>

              <div className="space-y-3">
                <div className="p-3 bg-zinc-950 border border-zinc-850 rounded-lg hover:border-emerald-500/40 transition-all duration-150">
                  <div className="flex items-center justify-between">
                    <span className="text-xs font-sans font-medium text-zinc-200">Google Chrome Extension</span>
                    <span className="text-[10px] text-emerald-400 font-mono bg-emerald-500/10 border border-emerald-500/20 px-1.5 py-0.5 rounded">v2.1</span>
                  </div>
                  <p className="text-[11px] text-zinc-500 mt-1">Compatible with Chromium, Brave, Arc, Edge, Opera, and Vivaldi.</p>
                  <button className="w-full mt-3 bg-zinc-900 border border-zinc-800 hover:bg-zinc-800 text-zinc-300 hover:text-zinc-100 py-1 rounded text-xs font-sans font-medium cursor-pointer transition-colors">
                    Install Chromium Extension
                  </button>
                </div>

                <div className="p-3 bg-zinc-950 border border-zinc-850 rounded-lg hover:border-emerald-500/40 transition-all duration-150">
                  <div className="flex items-center justify-between">
                    <span className="text-xs font-sans font-medium text-zinc-200">Firefox & Zen Browser Add-on</span>
                    <span className="text-[10px] text-emerald-400 font-mono bg-emerald-500/10 border border-emerald-500/20 px-1.5 py-0.5 rounded">v2.0</span>
                  </div>
                  <p className="text-[11px] text-zinc-500 mt-1">Full WebExtension support for Firefox, Zen Browser, LibreWolf, Waterfox, and Floorp.</p>
                  <button className="w-full mt-3 bg-zinc-900 border border-zinc-800 hover:bg-zinc-800 text-zinc-300 hover:text-zinc-100 py-1 rounded text-xs font-sans font-medium cursor-pointer transition-colors">
                    Install Firefox Add-on
                  </button>
                </div>
              </div>
            </div>

            <div className="mt-6 pt-4 border-t border-zinc-850">
              <span className="text-[10px] font-mono text-zinc-500 leading-normal block">
                Extensions only send URLs matching user-configured extension wildcards. Your private cookies and credential headers are never processed or sent externally.
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
