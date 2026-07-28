import React, { useState } from "react";
import { BookOpen, Terminal, Code, Cpu, Package, GitBranch, Copy, Check } from "lucide-react";

export function DevDocs() {
  const [activeTab, setActiveTab] = useState<"arch" | "tauri" | "install" | "package" | "contrib">("install");
  const [copiedText, setCopiedText] = useState<string | null>(null);

  const copyToClipboard = (text: string, id: string) => {
    navigator.clipboard.writeText(text);
    setCopiedText(id);
    setTimeout(() => setCopiedText(null), 2000);
  };

  const archContent = `// Bystro Core Download Engine: Rust Architecture
// High-performance asynchronous parallel TCP connection worker system

use tokio::sync::mpsc;
use tokio::fs::File;
use reqwest::header::{HeaderMap, HeaderValue, RANGE};
use std::sync::Arc;

pub struct Segment {
    pub id: usize,
    pub start_byte: u64,
    pub end_byte: u64,
    pub downloaded_bytes: u64,
}

pub struct BystroEngine {
    pub url: String,
    pub file_size: u64,
    pub max_connections: usize,
    pub chunk_size: u64,
}

impl BystroEngine {
    pub async fn download(&self, path: &str) -> Result<(), BystroError> {
        let (tx, mut rx) = mpsc::channel(100);
        let client = reqwest::Client::builder()
            .tcp_keepalive(Some(std::time::Duration::from_secs(60)))
            .build()?;
        
        let client_arc = Arc::new(client);
        let mut workers = vec![];
        
        for idx in 0..self.max_connections {
            let tx_clone = tx.clone();
            let client_clone = Arc::clone(&client_arc);
            let url_clone = self.url.clone();
            
            // Calculate segment ranges
            let start = idx as u64 * self.chunk_size;
            let end = if idx == self.max_connections - 1 { self.file_size } else { (idx as u64 + 1) * self.chunk_size - 1 };
            
            let handle = tokio::spawn(async move {
                let range_header = format!("bytes={}-{}", start, end);
                let mut request = client_clone.get(&url_clone);
                request = request.header(RANGE, HeaderValue::from_str(&range_header).unwrap());
                
                let mut response = request.send().await?;
                let mut file = File::create(format!("downloads_temp/segment_{}", idx)).await?;
                
                while let Some(chunk) = response.chunk().await? {
                    tokio::io::copy(&mut chunk.as_ref(), &mut file).await?;
                    tx_clone.send(EngineMessage::Progress { segment_id: idx, bytes: chunk.len() as u64 }).await;
                }
                Ok::<(), BystroError>(())
            });
            workers.push(handle);
        }
        Ok(())
    }
}`;

  const tauriContent = `// Tauri 2 Desktop IPC Command Bridge
// Exposes the core Rust download managers to the React/Vite client

#[tauri::command]
pub async fn add_download(
    state: tauri::State<'_, Arc<EngineState>>, 
    url: String, 
    connections: usize,
    category: String,
    priority: String
) -> Result<DownloadItem, String> {
    let mut db = state.database.lock().await;
    
    // Check ranges support and content length
    let meta = fetch_url_metadata(&url).await?;
    
    let item = DownloadItem::new(
        url,
        meta.name,
        meta.size,
        connections,
        category,
        priority
    );
    
    db.insert_download(&item)?;
    
    // Spawn async Tokio thread for downloading
    tokio::spawn(async move {
        let mut engine = BystroEngine::new(item);
        engine.start_download().await;
    });
    
    Ok(item)
}

#[tauri::command]
pub async fn toggle_download_state(
    state: tauri::State<'_, Arc<EngineState>>,
    id: String
) -> Result<(), String> {
    let mut scheduler = state.scheduler.lock().await;
    scheduler.toggle(id).await
}

#[tauri::command]
pub async fn get_sqlite_stats(
    state: tauri::State<'_, Arc<EngineState>>
) -> Result<SqliteReport, String> {
    let db = state.database.lock().await;
    db.get_db_report()
}`;

  const flatpakContent = `app-id: org.prestron.bystro
runtime: org.freedesktop.Platform
runtime-version: '23.08'
sdk: org.freedesktop.Sdk
sdk-extensions:
  - org.freedesktop.Sdk.Extension.rust-stable
command: bystro
finish-args:
  - --share=network
  - --share=ipc
  - --socket=x11
  - --socket=wayland
  - --filesystem=xdg-download
  - --filesystem=home:ro
modules:
  - name: bystro-backend
    buildsystem: simple
    build-commands:
      - cargo build --release
      - install -Dm755 target/release/bystro /app/bin/bystro
  - name: bystro-frontend
    buildsystem: simple
    build-commands:
      - pnpm build
      - cp -r dist/* /app/share/bystro/html/`;

  return (
    <div className="bg-zinc-950 border border-zinc-800 rounded-lg p-6" id="dev-docs-card">
      <div className="flex items-center justify-between border-b border-zinc-800 pb-4 mb-6">
        <div>
          <h2 className="text-lg font-sans font-semibold text-zinc-100 flex items-center gap-2">
            <BookOpen className="w-5 h-5 text-emerald-400" />
            Bystro Systems Architecture & Development SDK
          </h2>
          <p className="text-xs text-zinc-400 mt-1">
            Complete technical blueprint of the high-performance Linux download accelerator
          </p>
        </div>
        <div className="hidden sm:flex items-center gap-1 bg-zinc-900 border border-zinc-800 rounded p-1">
          <button
            onClick={() => setActiveTab("install")}
            className={`px-3 py-1 text-xs font-mono rounded transition-colors ${
              activeTab === "install" ? "bg-emerald-500/20 text-emerald-400 border border-emerald-500/30" : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            📦 Install Methods
          </button>
          <button
            onClick={() => setActiveTab("arch")}
            className={`px-3 py-1 text-xs font-mono rounded transition-colors ${
              activeTab === "arch" ? "bg-emerald-500/20 text-emerald-400 border border-emerald-500/30" : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            Core Engine (Rust)
          </button>
          <button
            onClick={() => setActiveTab("tauri")}
            className={`px-3 py-1 text-xs font-mono rounded transition-colors ${
              activeTab === "tauri" ? "bg-emerald-500/20 text-emerald-400 border border-emerald-500/30" : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            Tauri IPC
          </button>
          <button
            onClick={() => setActiveTab("package")}
            className={`px-3 py-1 text-xs font-mono rounded transition-colors ${
              activeTab === "package" ? "bg-emerald-500/20 text-emerald-400 border border-emerald-500/30" : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            Flatpak / AppImage
          </button>
          <button
            onClick={() => setActiveTab("contrib")}
            className={`px-3 py-1 text-xs font-mono rounded transition-colors ${
              activeTab === "contrib" ? "bg-emerald-500/20 text-emerald-400 border border-emerald-500/30" : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            SQLite Schema
          </button>
        </div>
      </div>

      {/* Mobile selector tabs */}
      <div className="sm:hidden grid grid-cols-2 gap-2 mb-4">
        <button
          onClick={() => setActiveTab("install")}
          className={`py-1.5 text-xs font-mono rounded text-center border ${
            activeTab === "install" ? "bg-emerald-500/10 text-emerald-400 border-emerald-500/35" : "bg-zinc-900 border-zinc-800 text-zinc-400"
          }`}
        >
          Install Methods
        </button>
        <button
          onClick={() => setActiveTab("arch")}
          className={`py-1.5 text-xs font-mono rounded text-center border ${
            activeTab === "arch" ? "bg-emerald-500/10 text-emerald-400 border-emerald-500/35" : "bg-zinc-900 border-zinc-800 text-zinc-400"
          }`}
        >
          Core Rust Engine
        </button>
        <button
          onClick={() => setActiveTab("tauri")}
          className={`py-1.5 text-xs font-mono rounded text-center border ${
            activeTab === "tauri" ? "bg-emerald-500/10 text-emerald-400 border-emerald-500/35" : "bg-zinc-900 border-zinc-800 text-zinc-400"
          }`}
        >
          Tauri IPC
        </button>
        <button
          onClick={() => setActiveTab("package")}
          className={`py-1.5 text-xs font-mono rounded text-center border ${
            activeTab === "package" ? "bg-emerald-500/10 text-emerald-400 border-emerald-500/35" : "bg-zinc-900 border-zinc-800 text-zinc-400"
          }`}
        >
          Packaging
        </button>
      </div>

      {/* Tab content area */}
      {activeTab === "install" && (
        <div className="space-y-4 font-sans">
          <div className="p-4 bg-zinc-900/40 border border-zinc-850 rounded-lg">
            <h3 className="text-sm font-semibold text-zinc-100 flex items-center gap-2 mb-3">
              <Package className="w-4 h-4 text-emerald-400" />
              📦 More Installation & Deployment Methods
            </h3>
            <p className="text-xs text-zinc-400 mb-4">
              Deploy Bystro as a background daemon, global CLI, Docker/Podman container, or natively via system package managers.
            </p>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-4 text-xs">
              {/* Docker */}
              <div className="p-3 bg-zinc-950 border border-zinc-850 rounded-lg space-y-2">
                <div className="flex items-center justify-between">
                  <span className="font-semibold text-zinc-200 flex items-center gap-1.5">
                    🐳 Docker
                  </span>
                  <span className="text-[10px] font-mono text-emerald-400 bg-emerald-500/10 border border-emerald-500/20 px-1.5 py-0.5 rounded">Daemon</span>
                </div>
                <div className="bg-zinc-900 p-2.5 rounded font-mono text-[11px] text-zinc-300 select-text overflow-x-auto">
                  docker run -d --name bystro --restart unless-stopped --stop-timeout 40 \<br />
                  &nbsp;&nbsp;-p 127.0.0.1:18442:18442 -v bystro-data:/app/data prestron/bystro:latest
                </div>
              </div>

              {/* From Source */}
              <div className="p-3 bg-zinc-950 border border-zinc-850 rounded-lg space-y-2">
                <div className="flex items-center justify-between">
                  <span className="font-semibold text-zinc-200 flex items-center gap-1.5">
                    🛠️ From Source
                  </span>
                  <span className="text-[10px] font-mono text-sky-400 bg-sky-500/10 border border-sky-500/20 px-1.5 py-0.5 rounded">Dev Setup</span>
                </div>
                <div className="bg-zinc-900 p-2.5 rounded font-mono text-[11px] text-zinc-300 select-text overflow-x-auto">
                  git clone https://github.com/prestron/bystro.git && cd bystro<br />
                  cp .env.example .env && pnpm install<br />
                  PORT=18442 pnpm dev
                </div>
              </div>

              {/* pnpm CLI */}
              <div className="p-3 bg-zinc-950 border border-zinc-850 rounded-lg space-y-2">
                <div className="flex items-center justify-between">
                  <span className="font-semibold text-zinc-200 flex items-center gap-1.5">
                    📦 pnpm Global CLI
                  </span>
                  <span className="text-[10px] font-mono text-amber-400 bg-amber-500/10 border border-amber-500/20 px-1.5 py-0.5 rounded">Fast hard-link</span>
                </div>
                <div className="bg-zinc-900 p-2.5 rounded font-mono text-[11px] text-zinc-300 select-text overflow-x-auto">
                  pnpm add -g bystro-desktop@latest --allow-build=rusqlite --allow-build=@swc/core && bystro
                </div>
              </div>

              {/* Arch Linux AUR */}
              <div className="p-3 bg-zinc-950 border border-zinc-850 rounded-lg space-y-2">
                <div className="flex items-center justify-between">
                  <span className="font-semibold text-zinc-200 flex items-center gap-1.5">
                    🐧 Arch Linux (AUR)
                  </span>
                  <span className="text-[10px] font-mono text-purple-400 bg-purple-500/10 border border-purple-500/20 px-1.5 py-0.5 rounded">User Service</span>
                </div>
                <div className="bg-zinc-900 p-2.5 rounded font-mono text-[11px] text-zinc-300 select-text overflow-x-auto">
                  yay -S bystro-bin && systemctl --user enable --now bystro.service
                </div>
              </div>

              {/* Nix Flake */}
              <div className="p-3 bg-zinc-950 border border-zinc-850 rounded-lg space-y-2">
                <div className="flex items-center justify-between">
                  <span className="font-semibold text-zinc-200 flex items-center gap-1.5">
                    🔧 Nix (Flake & Devbox)
                  </span>
                  <span className="text-[10px] font-mono text-cyan-400 bg-cyan-500/10 border border-cyan-500/20 px-1.5 py-0.5 rounded">Reproducible</span>
                </div>
                <div className="bg-zinc-900 p-2.5 rounded font-mono text-[11px] text-zinc-300 select-text overflow-x-auto">
                  # Nix Flake environment<br />
                  nix develop && pnpm dev<br />
                  # Or using devbox<br />
                  devbox run pnpm dev
                </div>
              </div>

              {/* Podman */}
              <div className="p-3 bg-zinc-950 border border-zinc-850 rounded-lg space-y-2">
                <div className="flex items-center justify-between">
                  <span className="font-semibold text-zinc-200 flex items-center gap-1.5">
                    🦭 Podman (Rootless Container)
                  </span>
                  <span className="text-[10px] font-mono text-rose-400 bg-rose-500/10 border border-rose-500/20 px-1.5 py-0.5 rounded">Rootless</span>
                </div>
                <div className="bg-zinc-900 p-2.5 rounded font-mono text-[11px] text-zinc-300 select-text overflow-x-auto">
                  mkdir -p data && podman unshare chown 1000:1000 ./data<br />
                  echo "CONTAINER_HOST=podman" &gt;&gt; .env<br />
                  podman compose --profile base up -d --build
                </div>
              </div>
            </div>

            {/* Faster/Leaner install tip */}
            <div className="mt-4 p-3 bg-emerald-500/10 border border-emerald-500/20 rounded-lg">
              <span className="font-semibold text-xs text-emerald-400 flex items-center gap-1 mb-1">
                ⚡ Faster / Leaner Install (Skip Native Build Overhead)
              </span>
              <p className="text-xs text-zinc-300 leading-relaxed">
                The native SQLite engine is optional for headless CLI servers. To skip post-install native warm-up step on CI/CD pipelines or low-powered hardware:
              </p>
              <div className="mt-2 bg-zinc-950 p-2 rounded font-mono text-[11px] text-emerald-300 border border-emerald-500/30 select-text">
                BYSTRO_SKIP_POSTINSTALL=1 pnpm install -g bystro-desktop
              </div>
            </div>
          </div>
        </div>
      )}

      {activeTab === "arch" && (
        <div className="space-y-4">
          <div className="flex items-center justify-between">
            <span className="flex items-center gap-1 text-xs text-zinc-400 font-mono">
              <Code className="w-3.5 h-3.5 text-emerald-400" /> core/src/engine.rs (Tokio/Reqwest Parallelizer)
            </span>
            <button
              onClick={() => copyToClipboard(archContent, "arch")}
              className="text-xs font-mono text-zinc-400 hover:text-zinc-200 flex items-center gap-1 border border-zinc-800 px-2 py-0.5 rounded bg-zinc-900/50"
            >
              {copiedText === "arch" ? <Check className="w-3.5 h-3.5 text-emerald-400" /> : <Copy className="w-3.5 h-3.5" />}
              {copiedText === "arch" ? "Copied" : "Copy Code"}
            </button>
          </div>
          <pre className="bg-zinc-900/50 border border-zinc-850 p-4 rounded-lg font-mono text-xs text-zinc-300 overflow-x-auto max-h-[420px] custom-scrollbar select-text">
            <code>{archContent}</code>
          </pre>
          <div className="p-4 bg-zinc-900/30 border border-zinc-850 rounded-lg">
            <h4 className="font-sans font-semibold text-xs text-zinc-200 mb-2 flex items-center gap-1.5">
              <Cpu className="w-4 h-4 text-emerald-400" /> Key Engine Highlights
            </h4>
            <ul className="text-xs text-zinc-400 space-y-1.5 list-disc pl-4 font-sans">
              <li><strong className="text-zinc-300">HTTP/HTTPS Multi-threading:</strong> Dynamic connection management with Tokio asynchronous tasks to load multiple buffers concurrently.</li>
              <li><strong className="text-zinc-300">Header-Aware Slicing:</strong> Requests are chunked intelligently depending on server parameters, bypassing single TCP congestion bottlenecks.</li>
              <li><strong className="text-zinc-300">Memory Safety:</strong> Built 100% in Rust, with zero manual garbage collection overhead, preventing crashes or data corruption during binary assembly.</li>
            </ul>
          </div>
        </div>
      )}

      {activeTab === "tauri" && (
        <div className="space-y-4">
          <div className="flex items-center justify-between">
            <span className="flex items-center gap-1 text-xs text-zinc-400 font-mono">
              <Terminal className="w-3.5 h-3.5 text-amber-400" /> src-tauri/src/commands.rs (IPC Handler)
            </span>
            <button
              onClick={() => copyToClipboard(tauriContent, "tauri")}
              className="text-xs font-mono text-zinc-400 hover:text-zinc-200 flex items-center gap-1 border border-zinc-800 px-2 py-0.5 rounded bg-zinc-900/50"
            >
              {copiedText === "tauri" ? <Check className="w-3.5 h-3.5 text-emerald-400" /> : <Copy className="w-3.5 h-3.5" />}
              {copiedText === "tauri" ? "Copied" : "Copy Code"}
            </button>
          </div>
          <pre className="bg-zinc-900/50 border border-zinc-850 p-4 rounded-lg font-mono text-xs text-zinc-300 overflow-x-auto max-h-[420px] custom-scrollbar select-text">
            <code>{tauriContent}</code>
          </pre>
          <div className="p-4 bg-zinc-900/30 border border-zinc-850 rounded-lg">
            <h4 className="font-sans font-semibold text-xs text-zinc-200 mb-2 flex items-center gap-1.5">
              <Code className="w-4 h-4 text-emerald-400" /> Desktop Webview Communication (Tauri 2.0)
            </h4>
            <p className="text-xs text-zinc-400 leading-relaxed font-sans">
              Bystro's user interface is constructed in React/TS and binds securely to Rust commands via Tauri's JSON-RPC bridge. When download links are pasted, the frontend calls the custom <code className="text-zinc-300">add_download</code> command, passing download settings to the Rust service which spawns high-performance concurrent workers.
            </p>
          </div>
        </div>
      )}

      {activeTab === "package" && (
        <div className="space-y-4">
          <div className="flex items-center justify-between">
            <span className="flex items-center gap-1 text-xs text-zinc-400 font-mono">
              <Package className="w-3.5 h-3.5 text-sky-400" /> org.prestron.bystro.yml (Flatpak Build Spec)
            </span>
            <button
              onClick={() => copyToClipboard(flatpakContent, "flatpak")}
              className="text-xs font-mono text-zinc-400 hover:text-zinc-200 flex items-center gap-1 border border-zinc-800 px-2 py-0.5 rounded bg-zinc-900/50"
            >
              {copiedText === "flatpak" ? <Check className="w-3.5 h-3.5 text-emerald-400" /> : <Copy className="w-3.5 h-3.5" />}
              {copiedText === "flatpak" ? "Copied" : "Copy Manifest"}
            </button>
          </div>
          <pre className="bg-zinc-900/50 border border-zinc-850 p-4 rounded-lg font-mono text-xs text-zinc-300 overflow-x-auto max-h-[420px] custom-scrollbar select-text">
            <code>{flatpakContent}</code>
          </pre>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div className="p-4 bg-zinc-900/30 border border-zinc-850 rounded-lg font-sans">
              <h4 className="font-semibold text-xs text-zinc-200 mb-2 flex items-center gap-1.5">
                <Package className="w-4 h-4 text-emerald-400" /> Packaging AppImage
              </h4>
              <p className="text-xs text-zinc-400 leading-relaxed mb-3">
                To compile Bystro as an independent AppImage file for generic Linux system support:
              </p>
              <div className="bg-zinc-950 p-2.5 rounded border border-zinc-800 text-[11px] font-mono text-zinc-300 select-text">
                # Compile rust binary & frontend asset bundle<br />
                pnpm build<br />
                # Run Tauri bundler for AppImage output<br />
                pnpm tauri build --bundles appimage
              </div>
            </div>

            <div className="p-4 bg-zinc-900/30 border border-zinc-850 rounded-lg font-sans">
              <h4 className="font-semibold text-xs text-zinc-200 mb-2 flex items-center gap-1.5">
                <GitBranch className="w-4 h-4 text-amber-400" /> Flatpak Compilation
              </h4>
              <p className="text-xs text-zinc-400 leading-relaxed mb-3">
                Build Bystro inside a sandboxed environment conforming strictly to Flatpak standards:
              </p>
              <div className="bg-zinc-950 p-2.5 rounded border border-zinc-800 text-[11px] font-mono text-zinc-300 select-text">
                flatpak-builder --force-clean build-dir org.prestron.bystro.yml<br />
                # Run compiled Flatpak locally<br />
                flatpak-builder --run build-dir org.prestron.bystro.yml bystro
              </div>
            </div>
          </div>
        </div>
      )}

      {activeTab === "contrib" && (
        <div className="space-y-4 font-sans">
          <div className="p-4 bg-zinc-900/30 border border-zinc-850 rounded-lg">
            <h4 className="font-semibold text-sm text-zinc-200 mb-3 flex items-center gap-1.5">
              <Terminal className="w-4 h-4 text-emerald-400" /> SQLite Schema Definition (Database Integrity)
            </h4>
            <p className="text-xs text-zinc-400 leading-relaxed mb-4">
              To persist downloads, settings, historical data, and connection ranges, Bystro utilizes a structured local SQLite database schema. Migrations run automatically on desktop boot.
            </p>

            <div className="space-y-3 font-mono text-xs text-zinc-300 bg-zinc-950 p-4 rounded border border-zinc-850 overflow-x-auto max-h-[300px] custom-scrollbar select-text">
              <div>
                <span className="text-zinc-500">-- SQLite schema for download management</span>
                <br />
                <span className="text-emerald-400">CREATE TABLE</span> <span className="text-zinc-200">downloads</span> (
                <div className="pl-4">
                  id <span className="text-amber-400">TEXT PRIMARY KEY</span>,
                  name <span className="text-amber-400">TEXT NOT NULL</span>,
                  url <span className="text-amber-400">TEXT NOT NULL</span>,
                  total_size <span className="text-amber-400">INTEGER NOT NULL</span>,
                  downloaded_bytes <span className="text-amber-400">INTEGER DEFAULT 0</span>,
                  status <span className="text-amber-400">TEXT DEFAULT 'idle'</span>,
                  priority <span className="text-amber-400">TEXT DEFAULT 'medium'</span>,
                  category <span className="text-amber-400">TEXT DEFAULT 'other'</span>,
                  connections_allocated <span className="text-amber-400">INTEGER DEFAULT 8</span>,
                  created_at <span className="text-amber-400">DATETIME DEFAULT CURRENT_TIMESTAMP</span>,
                  completed_at <span className="text-amber-400">DATETIME</span>
                </div>
                );
              </div>

              <div className="pt-2 border-t border-zinc-850">
                <span className="text-emerald-400">CREATE TABLE</span> <span className="text-zinc-200">segments</span> (
                <div className="pl-4">
                  download_id <span className="text-amber-400">TEXT</span>,
                  segment_id <span className="text-amber-400">INTEGER</span>,
                  start_byte <span className="text-amber-400">INTEGER NOT NULL</span>,
                  end_byte <span className="text-amber-400">INTEGER NOT NULL</span>,
                  downloaded <span className="text-amber-400">INTEGER DEFAULT 0</span>,
                  <span className="text-emerald-400">PRIMARY KEY</span> (download_id, segment_id),
                  <span className="text-emerald-400">FOREIGN KEY</span> (download_id) <span className="text-emerald-400">REFERENCES</span> downloads(id) <span className="text-emerald-400">ON DELETE CASCADE</span>
                </div>
                );
              </div>

              <div className="pt-2 border-t border-zinc-850">
                <span className="text-emerald-400">CREATE TABLE</span> <span className="text-zinc-200">settings</span> (
                <div className="pl-4">
                  key <span className="text-amber-400">TEXT PRIMARY KEY</span>,
                  value <span className="text-amber-400">TEXT NOT NULL</span>
                </div>
                );
              </div>
            </div>
          </div>

          <div className="p-4 bg-emerald-500/10 border border-emerald-500/20 rounded-lg">
            <h4 className="font-semibold text-xs text-emerald-400 mb-1 flex items-center gap-1.5">
              <GitBranch className="w-4 h-4" /> Open Source Contribution Guidelines
            </h4>
            <p className="text-xs text-zinc-300 leading-relaxed">
              Bystro is completely open source under the MIT license. Pull requests are welcomed for features like peer-to-peer (P2P) seeding support, adaptive dynamic chunk sizing based on ISP throttling, network mirror routing lists, and native plugins for CLI execution!
            </p>
          </div>
        </div>
      )}
    </div>
  );
}
