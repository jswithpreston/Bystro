# Architecture

```
 Browser                      Bystro desktop app (Tauri)
┌───────────┐  JSON-RPC   ┌──────────────────────────────────────────────┐
│ extension │───────────▶│ rpc_daemon  127.0.0.1:18442 (token, Host,     │
│ (MV3)     │  + token    │             Origin, size and rate limits)     │
└───────────┘             │      │                                        │
                          │      ▼                                        │
┌───────────┐  Tauri IPC  │ download_manager ──▶ download_engine          │
│ React UI  │◀───────────▶│  (task per          probe, plan segments,     │
│           │  + events   │   download,          verify, hash, move       │
└───────────┘             │   cancel tokens)         │                    │
                          │                          ▼                    │
                          │                    tcp_worker x N (ranges)    │
                          │      all state ──▶ sqlite_db (WAL)            │
                          └──────────────────────────────────────────────┘
```

## Components (`src-tauri/src`)

| File | Role |
|------|------|
| `main.rs` | Starts Tauri, opens the DB, creates the token, starts the daemon and the progress emitter |
| `rpc_daemon.rs` | Loopback JSON-RPC server for the extension, and `DaemonStatus` |
| `download_manager.rs` | Owns running downloads: start, pause, resume, delete; holds per-download browser context in memory |
| `download_engine.rs` | One download: probe the server, decide resume or restart, plan segments, run workers, hash, move into place |
| `tcp_worker.rs` | One segment: ranged GET, retries, positioned writes, progress persistence |
| `segment_allocator.rs` | Splits `[0, size)` into contiguous ranges (1 to 32, at least 1 MiB each) |
| `security.rs` | File name sanitizing, URL validation, connection clamping, collision-free paths |
| `ftp.rs` | FTP/FTPS backend: parse and validate the link, connect (passive, binary, optional `AUTH TLS`), `SIZE`/`MDTM`, `REST` resume into the `.part` file, retries, limiter, hash, move; in-memory credentials |
| `resolver.rs` | Web-page guard (`is_web_page`) and the optional `yt-dlp` resolver for video page URLs |
| `delegated.rs` | External backend: runs `yt-dlp` (streaming videos) or `megatools dl` (Mega) as the downloader, parses progress, pause = terminate, resume = rerun |
| `sites.rs` | File-sharing link resolvers (Google Drive, Dropbox, OneDrive, MediaFire) that yield a direct file URL for the range engine |
| `torrent.rs` | Torrent and magnet downloads on one librqbit `Session` (no session persistence; the database is the source of truth). Metadata is validated before any write, data goes to `<save dir>/.bystro-torrent-<id>` and is moved into place on completion; the torrent is removed from the session at completion (no seeding) |
| `meta.rs` | Link lookup for the Add Download dialog (`Content-Disposition`, size, category) |
| `sqlite_db.rs` | Persistence and embedded migrations |
| `commands.rs`, `progress.rs`, `dto.rs`, `state.rs` | Tauri commands, progress events, UI-facing types, shared state |

Frontend: `src/api.ts` is the only place that talks to Rust. `src/App.tsx` holds the UI and
`src/components/` the panels.

## Web pages and the resolver

After the probe, `download_engine.rs` checks whether the response is a web page: `text/html` or
XHTML, no `Content-Disposition: attachment`, and a file name not ending in .html/.htm/.xhtml. A page
is never saved. `resolver.rs` then runs `yt-dlp -J` (no shell, URL after `--`, 60 s timeout, killed
on drop; binary from `BYSTRO_YTDLP`, then `PATH`, then `~/.local/bin`). On success the row is
updated (`Database::set_resolved`: url and name), the resolver's User-Agent / Referer / Cookie are
merged into the request context, the direct URL is probed again and the download continues as usual.
On failure the row becomes `failed` with a human message. `meta::fetch_meta` runs the same logic for
the Add Download dialog and sets `viaResolver`. HLS/DASH results are rejected.

## Streaming videos, share links and Mega

Order inside `DownloadTask::execute`: (1) `sites::resolve` rewrites a share link to a direct URL in memory
(the stored URL stays the share link and is resolved again on resume; cookies the site set are merged into
the request context); (2) the probe; (3) if the response is a streaming manifest (`application/vnd.apple.mpegurl`,
`application/dash+xml`, or a `.m3u8`/`.mpd` path) the row is switched to `Kind::External` and
`delegated::run` takes over; (4) if it is a web page, `resolver::resolve_media` asks yt-dlp: a direct
progressive file continues in the range engine, a streaming-only result also goes to `delegated::run`.

`delegated::run` picks the helper from the URL (Mega host: megatools, otherwise yt-dlp), runs it with an
argument array in its own process group, working in `<temp>/<id>/`, and reads its output lines
(yt-dlp: `--progress-template download:%(progress)j` JSON; megatools: the percentage and `X of Y` text,
parsed leniently because that format is undocumented). Cancel sends SIGTERM to the group (SIGKILL after 3 s)
and returns `Paused` with the partial files kept. On success the produced file or folder is moved into the
save directory with a unique, sanitized name and the row is completed (SHA-256 for single files).
`security::validate_source` routes Mega hosts to `Kind::External` and refuses them when megatools is missing.
Test knobs: `BYSTRO_YTDLP`, `BYSTRO_MEGATOOLS`, `BYSTRO_SITES_TEST_HOSTS` (makes a local server play a site).
## FTP

`validate_source` classifies `ftp://` and `ftps://` links as `Kind::Ftp`; `download_manager` calls
`ftp::run`. The entry points (`add_download`, the daemon's `catch_download`) call
`ftp::split_credentials` first, so the stored URL has no userinfo and the login sits in a process-wide
in-memory map keyed by download id (dropped by `forget_context`). `run` loops over `attempt`: connect,
`SIZE` (a 550 plus a successful `CWD` means the link is a folder, which is refused), `MDTM`, then `REST`
from the `.part` file only if size and `MDTM` (kept in the `etag` column) match what the earlier
attempt saw. Progress goes through one segment row so the UI events are unchanged. Transient errors
(connection, 4xx) retry with the HTTP engine's backoff; 5xx replies, folders and bad paths are fatal.
Without `SIZE` the transfer still works but shows no percentage. Path components are percent-decoded and
rejected if they hold `..`, `/`, NUL, CR or LF.

## Data flow of a browser download

1. The extension sees a download, pauses the browser's copy and calls `catch_download` with
   the final URL, optional file name, referrer, user agent and (opt-in) cookies.
2. The daemon authenticates the request, validates the URL, sanitizes the name, inserts a row
   and asks the manager to start it.
3. The engine probes the server (HEAD, falling back to `Range: bytes=0-0`) for size, range
   support, ETag and `Content-Disposition`, then creates segments.
4. Workers download their ranges in parallel into `<app data>/partial/<id>.part`, saving
   progress about every 512 KiB or second.
5. On completion the engine checks the size, computes SHA-256, and moves the file into the
   save directory under a collision-free name. The extension then removes the browser's copy.

If the extension cannot reach Bystro or is not paired, it resumes the browser's own download.

## Storage

Per-user app data directory (Tauri `app_data_dir`): `bystro.db`, `rpc_token` (mode 0600) and
`partial/`. Finished files go to the configured save directory (default `~/Downloads/Bystro`).

### Schema (migrations in `src-tauri/migrations`)

- `downloads`: `id`, `name`, `url`, `total_size`, `downloaded_bytes`, `status`
  (`idle | queued | downloading | paused | completed | failed`), `priority`, `category`,
  `connections_count`, `created_at`, `completed_at`, `etag`, `last_modified`, `checksum`,
  `checksum_type`, `error`, `final_path`, `accept_ranges`
- `segments`: `download_id` (cascade), `segment_id`, `start_byte`, `end_byte`, `downloaded`, `status`
- `settings`: `key`, `value` (the app settings are one JSON document under key `app`)
- `logs`: capped message log shown in the UI
- `schema_version`: applied migrations

Browser cookies are deliberately not stored anywhere.

## Tests

See [CONTRIBUTING.md](../CONTRIBUTING.md). Rust tests live next to the code and in
`src-tauri/tests/` (engine scenarios, daemon over HTTP); `e2e/` drives real Chromium with the
extension against the headless `bystro-dev-daemon` binary.
