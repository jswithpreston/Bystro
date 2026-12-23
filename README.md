# Bystro Parallel Download Accelerator

> **High-Performance Multi-Threaded Download Manager** — Built with Rust (Tokio) + React + Tauri 2.0

Bystro splits HTTP/HTTPS files into parallel byte ranges, maximizing throughput on high-speed connections. Features embedded SQLite for crash-resilient state, real-time segment visualization, automatic file categorization by type, and a local JSON-RPC daemon (`localhost:18442`) for browser extension interception.

---

## ✨ Features

- **⚡ Parallel Range Downloads** — Up to 32 concurrent TCP workers with dynamic byte-range splitting
- **🌐 Browser Integration** — Local daemon intercepts downloads from Firefox, Chrome, Brave, Edge, Zen, Arc, Opera
- **💾 Crash-Resilient State** — Embedded SQLite persists progress; resume interrupted downloads instantly
- **📊 Real-Time Telemetry** — Live segment visualizer showing speed, progress, and active connections
- **🗂️ Auto-categorization** — Files are sorted into categories by extension and MIME type (a fixed rule set, not AI). The optional AI Organizer is advisory only and is currently disabled until in-app API-key support exists
- **📦 Linux first** — v1 targets Linux (Tauri bundles: `.deb`, `.rpm`, `AppImage`). Windows and macOS are out of scope until Linux is solid

---

## 🚀 Quick Start

### Prerequisites
- **Rust** 1.75+ (`rustup`)
- **Node.js** 18+ and **npm** 10+
- Linux: `pkg-config libssl-dev libsqlite3-dev libwebkit2gtk-4.1-dev` (or distro equivalents)

### Development

```bash
# Clone and install
git clone https://github.com/prestron/bystro.git
cd Bystro
npm install

# Start dev server (Express + Vite)
npm run dev

# For Tauri development (requires Tauri setup):
# npm run tauri dev
```

### Production Build

```bash
# Build frontend + Rust binary
npm run tauri build

# Output: src-tauri/target/release/bystro (or .exe/.app)
```

---

## 📦 Distribution Packages

Linux packages are built via the included packaging script:

```bash
# Install packaging deps (Ubuntu/Debian example)
sudo apt install -y dpkg-dev rpm fakeroot

# Build all formats
chmod +x packaging/build-all-linux-packages.sh
./packaging/build-all-linux-packages.sh
```

**Outputs in `./build-out/`:**
| Format | Distros |
|--------|---------|
| `.deb` | Debian, Ubuntu, Mint, Pop!_OS |
| `.rpm` | Fedora, RHEL, openSUSE |
| `AppImage` | Universal Linux |
| `tar.gz` | Generic / manual install |

> **Note:** Docker, Homebrew, AUR, Nix, Flatpak, and Scoop packages are not yet published. Contributions welcome!

---

## 🛠️ Technology Stack

| Layer | Technology |
|-------|------------|
| **Frontend** | React 18 + TypeScript + Vite |
| **Styling** | Tailwind CSS 4 + Lucide Icons |
| **Desktop Shell** | Tauri 2.0 |
| **Async Core** | Rust + Tokio |
| **HTTP** | Reqwest + Hyper (Range headers, connection pooling) |
| **Database** | Rusqlite (embedded SQLite) |
| **IPC** | Hyper JSON-RPC (localhost:18442) |

---

## 🦊 Browser Extension

1. Build the per-browser packages: `npm run build:extension` → `extension/dist/chrome` and `extension/dist/firefox`
   (Chrome/Edge/Brave: *Load unpacked* on the `chrome` folder; Firefox: *Load Temporary Add-on* on `firefox/manifest.json`)
2. **Pair it once:** in the Bystro app open *Browser Integration*, copy the key, and paste it into the extension's settings page. Bystro rejects any request without it.
3. Click a download link. The extension pauses the browser's copy and sends the URL to `http://127.0.0.1:18442` (`catch_download`); Bystro reads the real size and name from the server and starts the parallel download. If Bystro isn't running, the browser download continues as normal.

Logged-in or signed-URL downloads need *Settings → Send cookies to Bystro* (grants the optional all-sites permission). Cookies are kept in memory only, so such a download can't be resumed after Bystro restarts. Links on pages where interception is blocked can be sent from the popup or the *Download with Bystro* right-click menu.

Extension source: `./extension/` (Manifest V3)

---

## 🏗️ Project Structure

```
├── src/                    # React frontend
│   ├── components/         # UI components (SegmentVisualizer, AIOrganizer, etc.)
│   └── App.tsx
├── src-tauri/              # Rust backend
│   ├── src/
│   │   ├── download_engine.rs   # Parallel range orchestration
│   │   ├── tcp_worker.rs        # Individual segment downloader
│   │   ├── segment_allocator.rs # Byte-range division
│   │   ├── sqlite_db.rs         # Persistence layer
│   │   ├── rpc_daemon.rs        # Browser extension JSON-RPC server
│   │   └── commands.rs          # Tauri IPC commands
│   └── Cargo.toml
├── packaging/              # Linux package build scripts
└── extension/              # Browser WebExtension (Manifest V3)
```

---

## 🤝 Contributing

1. Fork the repo
2. Create a feature branch (`git checkout -b feat/amazing-feature`)
3. Commit changes (`git commit -m 'feat: add amazing feature'`)
4. Push and open a Pull Request

**Code style:** `cargo fmt && npm run lint` before committing.

---

## 📄 License

MIT License — Copyright (c) 2026 Preston Munu / Prestron Systems

See [LICENSE](LICENSE) for full text.

---

## Not in v1

These are deliberately not implemented, so the app does not pretend to offer them: download scheduler and post-download actions (shutdown/suspend/run script), clipboard link monitoring, proxy support, per-download custom headers, system tray, drag-and-drop URLs, queue import/export, Flatpak and Windows/macOS builds.
