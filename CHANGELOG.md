# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.0.0/) and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

This file only lists behaviour that exists in the code. Earlier entries for 2.0.0 and 2.1.0
claimed features that were not implemented (resume, checksum verification, three migrations,
an extension that started downloads, AI categorization); they have been removed rather than
kept as history. See [ROADMAP.md](ROADMAP.md) for what is done and what is not.

## [Unreleased]

### Added (browser extension)

- **Starts Bystro when needed:** if the app is not running when a download, context-menu send or video button needs it, the extension opens a `bystro://wake` link (Firefox asks once whether to open Bystro; tick always allow), waits for the app, then carries on and takes the download over. Only a local link is opened; no new data leaves the browser. New setting *Start Bystro automatically when a download needs it* (on by default). If Bystro still cannot be started the browser downloads the file itself.
- **IDM-style takeover with confirmation:** intercepted browser downloads start in Bystro right away and a small Bystro popup window opens in front of the browser (file name, host, size, live progress, speed) with **Start download** (keep) or **Cancel** (stop and delete everything downloaded). Closing the window keeps the download. New setting *When Bystro takes over a download*: ask in a browser popup (default), ask in the Bystro window, or do not ask (notification only).
- **Changed:** the extension now intercepts all files by default (minimum size 0, was 1 MB); the size choices remain in settings.

- **Video detection (opt-in, like Internet Download Manager):** a *Download with Bystro* button appears when you hover a video, and the toolbar popup lists the videos, audio files and streams a page loaded, one click each. Off by default; switching it on asks for the all-sites permission in the extension's settings. Only response headers are read; nothing is sent until you click.
- **Extension: download the current page and find downloads on it.** The popup has *Download this
  page* (disabled with a reason when Bystro is off or not paired) and *Find downloads on this
  page*, an on-demand scan (`activeTab` + `scripting`, no host permissions) that lists files,
  media, magnet, `.torrent`, FTP and file-sharing links as a checklist and sends the selection one
  by one. Right-click menu: *Download page / link / media with Bystro* (links may be http, https,
  ftp, ftps or magnet). Added `docs/PRIVACY.md`, `docs/EXTENSION_TESTING.md`, and AMO listing
  text and signing steps in `docs/EXTENSION_PUBLISHING.md`.
- **Packaging (Flatpak, Fedora):** `packaging/flatpak/` holds a Flatpak manifest, desktop file,
  AppStream metainfo, icons and generated offline `cargo-sources.json`/`node-sources.json`
  for `io.github.jswithpreston.Bystro`; `packaging/fedora/bystro.spec` is a COPR-style spec; the
  `.rpm` now uses the same desktop template (magnet and torrent handlers); `docs/INSTALL.md` and
  `docs/FLATHUB_SUBMISSION.md` are new. The Flatpak built and started locally (from a local copy of the tree); it was NOT linted
  with flatpak-builder-lint unless noted in the roadmap, and nothing was submitted to Flathub.
- **Video pages that refuse Bystro now work through yt-dlp** (found by trying a real TikTok link):
  a server that answers the direct check with an HTTP error (TikTok: 403) is treated as a page and
  sent to the yt-dlp resolver; yt-dlp's `cookies` field is forwarded as a proper `Cookie` header;
  and when the resolved media link is refused to anyone but yt-dlp's own session, yt-dlp downloads
  the file itself. Verified once against a real TikTok video (3.5 MB), nothing else.
- Add Download dialog: lookups wait until you stop typing, a failed lookup stays visible in the
  dialog, and an explicit **Add anyway** button adds a link whose lookup failed.


### Added

- **Streaming-only videos**: HLS/DASH manifests and pages that only offer streaming formats are
  downloaded by yt-dlp (joined by ffmpeg) through the new external backend (`delegated.rs`), with
  progress, pause/resume (partials kept), a speed limit passed as `--limit-rate`, and the result
  moved into the save directory. Previously such pages were refused. Verified with the real yt-dlp
  and ffmpeg against a locally generated HLS stream; not against real streaming sites.
- **File-sharing links** (`sites.rs`): Google Drive (including the virus-scan confirmation page),
  Dropbox, OneDrive (personal) and MediaFire links are resolved to the direct file and downloaded by
  the normal range engine. Tested only against hand-written approximations of the sites' pages;
  real-site behaviour is unverified and these sites change often.
- **Mega via megatools**: `mega.nz` / `mega.co.nz` file and folder links run `megatools dl`
  (`BYSTRO_MEGATOOLS` overrides the program). Without megatools the link is refused with an install
  hint. Tested only with a scripted stand-in; real Mega was never contacted.
- yt-dlp is now started with `--ignore-config`.
- **FTP / FTPS backend** (`ftp.rs`, `suppaftp` + rustls): `ftp://` and `ftps://` (explicit TLS)
  single-file downloads with passive mode, binary type, `SIZE` for the total, `REST` resume from the
  `.part` file (checked against size and `MDTM`), retries with backoff, the global speed limit, pause,
  SHA-256 and the usual save-directory move. Folders and `..` / CR-LF paths are refused. Credentials in
  the link are used for the connection only: they are removed from the stored URL and kept in memory, so
  a restarted app asks for them again. Tested against a real local server (libunftp), no internet;
  FTPS tested with a self-signed certificate. Never run against a public FTP server.
- **Torrents and magnet links** (`torrent.rs`, librqbit): magnet links, `.torrent` URLs and local
  `.torrent` files (new `add_torrent_file` command and an "Open .torrent file" button). Metadata phase
  with a 3 minute limit, progress and global speed limit, pause/resume/delete, multi-file torrents as a
  folder, no seeding after completion. File names from torrent metadata are validated. Launch arguments
  (`magnet:` link or `.torrent` path) are added, also to an already running instance
  (`tauri-plugin-single-instance`). The `.desktop` file declares the magnet and torrent handlers.
  Download rows show a kind badge. Tested with local seeds only; real swarms, DHT and trackers untested.

- **Web-page guard**: a link that answers with an HTML page (no `attachment` disposition, name
  not ending in .html/.htm/.xhtml) is no longer saved as if it were the file.
- **Video-page resolver** (`resolver.rs`): when the guard triggers, Bystro asks the optional
  external `yt-dlp` for a direct media file and downloads that, named from the video title. Without
  yt-dlp the download fails with a clear message. HLS/DASH-only results are refused. The Add Download
  dialog shows the real name and size and a "Resolved with yt-dlp" note. Tested only against a fake yt-dlp.
- **Firefox-only extension.** The extension ships for Firefox (free on addons.mozilla.org); the
  Chrome package is dropped from CI and the release. `npm run build:extension` emits
  `extension/dist/firefox` (needs Firefox 140+, declares `data_collection_permissions: none`) and
  an internal `extension/dist/chromium-test` used only by the Playwright e2e. The release
  attaches `bystro-extension-firefox-<version>.zip` and a `.xpi` copy.
- **`npm run test:e2e-firefox`** and a CI job `e2e-firefox`: real headless Firefox with the built
  add-on loaded, paired through the options page, against the real daemon.
- `docs/EXTENSION_PUBLISHING.md`: AMO account, `web-ext lint`/`sign`, listing and privacy policy.
- **Download engine** (Rust, Tokio, Reqwest): parallel HTTP range downloads with 1 to 32
  connections and a 1 MiB minimum segment size. The size, range support and ETag come from the
  server, not from the caller. Servers without range support fall back to a single stream.
- **Pause, resume, cancel**: each download is owned by a task manager. Progress is saved to
  SQLite and resume continues from the last byte written, after checking the ETag or
  Last-Modified and the size. A changed file restarts the download.
- **Retries**: per-segment retry with exponential backoff and jitter, honouring `Retry-After`
  on 429 and 503. A mid-stream failure resumes from the last good byte.
- **File naming**: a download handed over without a name is named from the server's
  `Content-Disposition`, then from the final URL, always through the file-name sanitizer.
- **Speed limit and queue**: a global speed limit shared by all downloads (applies to running
  downloads), and a download queue with a simultaneous-downloads setting (default 3) that starts
  waiting downloads by priority.
- **Integrity check**: an expected SHA-256 (RPC `sha256`), a `Digest` header or `Content-MD5` is
  verified; a mismatch fails the download and nothing is saved.
- **Open, show in folder, retry** for downloads; a native folder picker for the save directory.
- **Failure reporting**: a failed download is marked `failed` with an error message.
- **SHA-256**: the finished file is hashed and the hash is stored. It is not compared with a
  server-provided checksum.
- **SQLite persistence**: embedded migrations (two so far), WAL mode, typed settings.
- **Browser extension** (Manifest V3, Firefox only): hands browser downloads to
  Bystro, falls back to the browser if Bystro is unavailable, and shows daemon state on the
  toolbar badge. Needs a one-time pairing token. Optional cookie forwarding for logged-in
  downloads (kept in memory only).
- **Local JSON-RPC daemon** on `127.0.0.1:18442`: bearer-token auth, Host and Origin checks,
  64 KiB body limit, connection cap and timeouts. See [docs/RPC_API.md](docs/RPC_API.md).
- **Desktop UI** connected to the engine through Tauri commands and progress events.
- **Tests and CI**: Rust unit, property and integration tests, Vitest, extension tests, and a
  Playwright end-to-end test of the real extension against the real daemon.

### Changed

- Output paths come from the sanitized file name inside the configured save directory.
  Existing files are never overwritten (`name (1).ext`).
- Linux is the only supported platform for v1.

### Removed

- The simulated demo backend as a product feature, the fake scheduler, SQL console, clipboard
  and TCP-optimization settings, and the in-app developer docs.

### Not implemented

Scheduler, clipboard monitoring, proxy support, download queue and speed limiting, system tray,
AI organizer (disabled), Windows and macOS builds, and release packaging.

## [1.x]

Previous Python/GTK implementation. No longer maintained.

---

## Release checklist

- [ ] Bump the version in `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`
      and `extension/manifest.json` (keep them equal)
- [ ] Move the Unreleased notes under the new version in this file
- [ ] CI is green on the release commit
- [ ] Tag it: `git tag -a vX.Y.Z -m "Release vX.Y.Z"` and push the tag
- [ ] Submit the Firefox extension package (`bystro-extension-firefox-<version>.zip` from the release) to addons.mozilla.org; see docs/EXTENSION_PUBLISHING.md
