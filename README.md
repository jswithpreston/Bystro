<p align="center">
  <img src="bystro-logo/logo/horizontal-color.svg" alt="Bystro" width="360">
</p>

# Bystro

**Every download, in parallel.**

> **High-Performance Multi-Threaded Download Manager** — Built with Rust (Tokio) + React + Tauri 2.0

Bystro splits HTTP/HTTPS files into parallel byte ranges, maximizing throughput on high-speed connections. Features embedded SQLite for crash-resilient state, real-time segment visualization, automatic file categorization by type, and a local JSON-RPC daemon (`localhost:18442`) for browser extension interception.

---

## ✨ Features

- **⚡ Parallel Range Downloads** — Up to 32 concurrent TCP workers with dynamic byte-range splitting
- **🌐 Browser Integration** — The Bystro Firefox extension hands browser downloads to the local daemon and starts Bystro itself when it is not running (Firefox only; there is no Chrome extension)
- **💾 Crash-Resilient State** — Embedded SQLite persists progress; resume interrupted downloads instantly
- **📊 Real-Time Telemetry** — Live segment visualizer showing speed, progress, and active connections
- **🗂️ Auto-categorization** — Files are sorted into categories by extension and MIME type (a fixed rule set, not AI). The optional AI Organizer is advisory only and is currently disabled until in-app API-key support exists
- **📦 Linux first** — v1 targets Linux (Tauri bundles: `.deb`, `.rpm`, `AppImage`). Windows and macOS are out of scope until Linux is solid

---

## Verification status of download types

Green tests and CI show the code works as designed. They are not proof that it works on the real
services. Treat the rows marked "stand-in" as "designed for" until you have seen a real link work.

| Download type | Tested against | Real service verified? |
| --- | --- | --- |
| Plain http(s) files (parallel, resume, limits) | local test servers, CI full-app e2e | yes: owner tried a real file once |
| Firefox extension hand-off | real headless Firefox + real daemon | yes (local) |
| Video pages (TikTok etc.) | real yt-dlp, a real TikTok video end to end, local streams | yes: TikTok once; owner also tried other video sites once |
| Streaming (HLS/DASH) | real yt-dlp + ffmpeg on a local stream | local stream only |
| Dropbox, OneDrive, MediaFire | hand-written approximations of their pages | yes: owner tried each once (reported working) |
| Google Drive | hand-written approximation of its pages | **no**: not yet tried on a real file |
| Mega | scripted stand-in for megatools | yes: owner tried once (reported working) |
| FTP / FTPS | one local libunftp server | yes: owner tried a real FTP file once (FTPS not tried) |
| Torrents and magnet links | a seeder on 127.0.0.1, DHT off | yes: owner tried a real magnet and .torrent once |

"Owner tried once" means a single manual try on one machine, reported by the owner, not a repeatable
test. These services change often, so a link that works today may break later.

To confirm on your machine, try one real link of each kind: a Drive file, a Linux ISO magnet link, a
TikTok video, a public FTP file.

## 🚀 Quick Start

### Prerequisites
- **Rust** (stable, via `rustup`)
- **Node.js** 22 and **npm**
- Linux build libraries for Tauri 2: `libwebkit2gtk-4.1-dev libgtk-3-dev libssl-dev pkg-config`
  (names differ per distro; SQLite is bundled, so `libsqlite3-dev` is not needed)

### Development

```bash
git clone https://github.com/jswithpreston/Bystro.git
cd Bystro
npm install
npm run tauri dev      # desktop app with hot reload
```

`npm run dev` starts only the web UI in a browser tab, which cannot reach the Rust engine and
says so.

### Production build

```bash
npm run tauri build
```

Output: `src-tauri/target/release/bundle/{deb,rpm,appimage}/` and the raw binary
`src-tauri/target/release/bystro-desktop`. To build only some formats:
`npm run tauri build -- --bundles deb,rpm`. Add `-- --locked` after that to make Cargo refuse to
change `Cargo.lock`. Building an `.rpm` needs `rpm-build`; a `.deb` needs `dpkg`. The AppImage
step downloads helper tools on first use, so it needs network access.

Install guide for Fedora (KDE), Flatpak, deb and AppImage: [docs/INSTALL.md](docs/INSTALL.md).
Flatpak/Flathub packaging (not built or published yet): [packaging/flatpak/](packaging/flatpak/README.md),
[docs/FLATHUB_SUBMISSION.md](docs/FLATHUB_SUBMISSION.md).

### Releases

Pushing a tag such as `v2.1.0` runs `.github/workflows/release.yml`. It checks that the tag
equals the version in `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and
`extension/manifest.json`, builds the `.deb`, `.rpm`, AppImage and the Firefox
extension (`bystro-extension-firefox-<version>.zip` plus an identical `.xpi` copy), and attaches them to a GitHub release together with a `SHA256SUMS` file
(`sha256sum --check SHA256SUMS`). Cut a release with:

```bash
npm run version:bump -- 2.1.0   # edits all four files and both lockfiles
npm run version:check           # confirms they agree
git commit -am "chore: release 2.1.0" && git tag v2.1.0 && git push --tags
```

Artifacts are checksummed, not code-signed. An Arch `PKGBUILD` lives in `packaging/arch/`
(run `update-pkgbuild.sh <version>` after the tag exists). Flatpak and Docker images are not
provided: Flatpak would need network and file-portal permissions that have not been worked
out, and a desktop download manager gains nothing from a container.

---

## 🛠️ Technology Stack

| Layer | Technology |
|-------|------------|
| **Frontend** | React 19 + TypeScript + Vite |
| **Styling** | Tailwind CSS 4 + Lucide Icons |
| **Desktop Shell** | Tauri 2 |
| **Async Core** | Rust + Tokio |
| **HTTP** | Reqwest (client, range requests) + Hyper (extension daemon) |
| **Database** | Rusqlite (embedded, bundled SQLite) |
| **Extension link** | JSON-RPC over loopback, `127.0.0.1:18442` |

How the pieces fit: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Extension protocol:
[docs/RPC_API.md](docs/RPC_API.md).

---

## 🦊 Browser Extension

The extension ships for **Firefox only** (publishing on addons.mozilla.org is free; the Chrome
Web Store charges a fee). There is no Chrome package. A Chromium build exists solely as an internal
test harness for Playwright and is never released.

1. Build it: `npm run build:extension` writes `extension/dist/firefox`. Load it temporarily with
   `about:debugging#/runtime/this-firefox` -> *Load Temporary Add-on...* -> pick
   `extension/dist/firefox/manifest.json` (needs Firefox 140 or newer; it is removed when Firefox
   restarts). Publishing and signing: [docs/EXTENSION_PUBLISHING.md](docs/EXTENSION_PUBLISHING.md).
2. **Pair it once:** in the Bystro app open *Browser Integration*, copy the key, and paste it into the extension's settings page. Bystro rejects any request without it.
3. Click a download link. The extension pauses the browser's copy and sends the URL to `http://127.0.0.1:18442` (`catch_download`); Bystro reads the real size and name from the server and starts the parallel download. By default Bystro takes every download (no minimum size) and a small Bystro popup window opens in front of the browser, IDM style: the file name, size and live progress, with **Start download** (keep) or **Cancel** (stop and delete everything written); the download is already running behind it. In the extension settings (*When Bystro takes over a download*) you can ask in the Bystro window instead, or not ask at all. If Bystro isn't running, the browser download continues as normal.

Logged-in or signed-URL downloads need *Settings → Send cookies to Bystro* (grants the optional all-sites permission). Cookies are kept in memory only, so such a download can't be resumed after Bystro restarts. Links on pages where interception is blocked can be sent from the popup or the right-click menu.

On the page you are on: the popup's **Download this page** sends the page address (Bystro's engine resolves video pages with yt-dlp, streams, magnet and file-sharing pages), **Find downloads on this page** scans that one tab when you click (permission `activeTab`, no broad host access) and lists files, media, magnet, `.torrent`, FTP and file-sharing links to tick and send, and the right-click menu has *Download page / link / media with Bystro*. Optionally (off by default; needs the all-sites permission) turn on **Detect videos and show a Download button** in the extension settings for an Internet Download Manager style flow: hover a video and click *Download with Bystro*, or open the popup to see every video, audio file and stream the page loaded. Manual test plan: [docs/EXTENSION_TESTING.md](docs/EXTENSION_TESTING.md). Privacy: [docs/PRIVACY.md](docs/PRIVACY.md).

Extension source: `./extension/` (Manifest V3)

---

## Videos from sites like TikTok

A page address (for example a TikTok or YouTube link) is a web page, not a video file.
Bystro never saves a web page as a download. If a link answers with HTML, Bystro asks
[yt-dlp](https://github.com/yt-dlp/yt-dlp), if it is installed, to find the real video file behind the
page, then downloads that file with the usual parallel engine.

- **yt-dlp is optional and separate.** Install it yourself: `sudo dnf install yt-dlp` or `pipx install yt-dlp`
  (Bystro also looks in `~/.local/bin`). Without it, such a link fails with a message that says so.
- **What works:** sites where yt-dlp can return one direct file over http(s) with audio and video together.
  The Add Download dialog shows the real name and size and the note "Resolved with yt-dlp".
- **Streaming-only sites** (HLS/DASH) are handled by the next section.
- **Resume:** the media address is saved, but the headers yt-dlp supplied are kept in memory only, so a
  resume after restarting Bystro may be refused by the site; retry the download to resolve it again.
- **Status:** the direct-file path is tested against a fake yt-dlp; never against real TikTok or YouTube.
- **Legal:** only download content you have the right to download. You are responsible for following
  the terms of the site and the law where you live.

---

## Streaming videos

Many sites only publish a video as a stream (HLS `.m3u8` or DASH `.mpd`), as many small pieces
that must be joined. Bystro cannot range-download those, so it lets **yt-dlp** do the whole
download and join the pieces with **ffmpeg** into one `.mp4`.

- **Tools needed:** `yt-dlp` and `ffmpeg` (`sudo dnf install yt-dlp ffmpeg`, or `sudo apt install ffmpeg`
  plus `pipx install yt-dlp`). Without them the download fails with a message that says what to install.
- **What triggers it:** a link to a `.m3u8`/`.mpd` manifest, or a web page where yt-dlp finds only
  streaming formats. The Add Download dialog shows the video title and no size (it is not known up front).
- **Progress, pause and resume:** progress comes from yt-dlp (the total is an estimate). Pause stops
  yt-dlp and keeps the pieces already fetched; Resume runs yt-dlp again and it continues from them.
- **Speed limit:** the global limit is passed to yt-dlp when it starts (`--limit-rate`); changing the
  limit while a streaming download runs takes effect on the next pause and resume.
- **Not carried over:** browser cookies and headers are not passed to yt-dlp, so pages that need a login do
  not work this way. yt-dlp ignores your own yt-dlp config file when run by Bystro.
- **Status:** tested for real here with a tiny HLS stream made by ffmpeg and served from the local machine
  (see `src-tauri/tests/external_tools.rs`). Real streaming sites were not tried.

---

## File-sharing links

Share-page links are turned into the real file address, then downloaded by the normal parallel engine
(so resume, the speed limit and hash checks still work).

| Site | Links understood | How |
|---|---|---|
| Google Drive | `drive.google.com/file/d/ID/view`, `open?id=ID`, `uc?id=ID` | Follows the "can't scan for viruses" confirmation page. Private files fail with "sign in required". Folders, Docs, Sheets and Slides are not supported. |
| Dropbox | `dropbox.com/s/...`, `/scl/fi/...?rlkey=...` | `dl=0` becomes `dl=1`. Folder links arrive as a zip. |
| OneDrive (personal) | `1drv.ms/...`, `onedrive.live.com/...` | Uses OneDrive's public share API. Work or school (SharePoint) links are not supported. |
| MediaFire | `mediafire.com/file/...` | Reads the Download button on the page. Password-protected files are not supported. |
| Mega | `mega.nz` / `mega.co.nz` file and folder links | Needs `megatools` (`sudo dnf install megatools` / `sudo apt install megatools`). A folder arrives as a folder. |

**Honest limits.** These sites change their pages often and Bystro was written without access to them. The
code was tested only against hand-written approximations of their pages served from a local test server
(fixtures in `src-tauri/tests/fixtures/sites/`), so **behaviour on the real sites is unverified** and may
break when a site changes. Mega was tested only with a scripted stand-in for megatools (the real megatools
program was only checked on a malformed link); real Mega downloads were never run. If a link fails, open
an issue with the error text.

---
## FTP links

Paste an `ftp://` or `ftps://` link to a single file; the Add Download dialog shows its name and size.
Resume, the speed limit and pause work like other downloads.

- A user name and password in the link (`ftp://user:pass@host/file`) are used for the connection only.
  They are not saved: after restarting Bystro an FTP download that needs a password has to be added again.
- `ftp://` is not encrypted. Use `ftps://` (explicit TLS, valid certificate required) when the server has it.
- Not supported: folders or recursive downloads, implicit FTPS (port 990), active mode, SFTP.
- Tested against a local test server only, not against public FTP servers.

## Torrents and magnet links

Bystro downloads `magnet:` links, `.torrent` URLs (http/https) and local `.torrent` files with the
built-in [librqbit](https://github.com/ikatson/rqbit) client. Nothing extra to install.

- **Add one:** paste a magnet link or a `.torrent` URL in Add Download, or press "Open .torrent file".
  When Bystro is your default handler (the packaged `.desktop` file declares `x-scheme-handler/magnet`
  and `application/x-bittorrent`), clicking a magnet link or opening a `.torrent` adds it, also while
  Bystro is already running.
- **Metadata:** a magnet first shows "Fetching torrent metadata..."; if no peer provides it within
  3 minutes the download fails with a clear message.
- **Result:** one file, or a folder for a multi-file torrent, in your save folder. Data is written to a
  hidden `.bystro-torrent-<id>` folder first and moved into place when complete. Pause keeps it; resume
  hash-checks what is there and continues; delete removes it. The global speed limit applies.
- **No seeding:** when a torrent finishes Bystro removes it from the engine, so nothing is uploaded
  afterwards. While downloading, BitTorrent still exchanges pieces with the peers it is connected to.
- **Untrusted names:** a torrent whose file names contain `..`, separators, NUL or empty parts is refused
  before anything is written.
- **Status:** tested with local seeds on 127.0.0.1 only (no DHT, no trackers). Real swarms, DHT and
  trackers have not been tested.
- **Legal:** only download what you have the right to download. You are responsible for following the
  law where you live.

---

## 🏗️ Project Structure

```
├── src/                    # React frontend (api.ts is the only bridge to Rust)
├── src-tauri/
│   ├── src/                # engine, daemon, database (see docs/ARCHITECTURE.md)
│   ├── tests/              # engine scenarios and daemon tests
│   └── migrations/         # embedded SQL migrations
├── extension/              # Browser extension (Manifest V3) and its tests
├── e2e/                    # Playwright: real Chromium + extension + daemon
├── docs/                   # architecture and RPC reference
├── scripts/                # version check and bump, with tests
└── packaging/              # Arch PKGBUILD and bystro.desktop (deb, rpm, AppImage come from Tauri)
```

---

## 🩺 Troubleshooting

| Symptom | Fix |
|---------|-----|
| UI says "engine not reachable" | You opened the web UI in a browser. Use `npm run tauri dev` |
| Extension badge shows `!` | The extension is not paired. Paste the key from *Browser Integration* into the extension settings |
| Extension badge shows `off` | Bystro is not running, or another program holds port 18442 (the app logs this) |
| A download keeps restarting | The server's file changed (different ETag or size), so the partial file was discarded |
| Logged-in download fails after restarting Bystro | Cookies are never stored. Click the link again in the browser |
| Download fails with "ignored the range request" | The server does not support resuming reliably. Retry; Bystro falls back to one connection when ranges are not advertised |

---

## 🔒 Privacy and security

Bystro runs locally and has no telemetry. The extension talks only to the app on your computer.
The (currently disabled) AI Organizer would send download names, categories and the save path to
Google's Gemini API, and will be opt-in with your own key. Details and the threat model:
[SECURITY.md](SECURITY.md).

---

## 🤝 Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, the checks CI runs, and PR guidelines.

---

## 📄 License

MIT. See [LICENSE](LICENSE). Copyright (c) 2026 jswithpreston (Prestron)

---

## Not in v1

These are deliberately not implemented, so the app does not pretend to offer them: download scheduler and post-download actions (shutdown/suspend/run script), clipboard link monitoring, proxy support, per-download custom headers, system tray, drag-and-drop URLs, queue import/export, Flatpak and Windows/macOS builds.
