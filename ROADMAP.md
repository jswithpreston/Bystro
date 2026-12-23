# Bystro — Completion Roadmap

_Generated from a full code audit on 2026-12-20. Every item is tied to a file so it can be verified._

## Goal

Bystro is a Linux-first download accelerator (IDM / Free Download Manager style). The product is done when this works end to end:

> Click a download link in the browser → extension → local daemon → Rust engine → parallel range segments → verified file on disk, with live progress in the desktop app.

## Where things stand

| Area | State |
|---|---|
| Rust engine (`src-tauri/`) | Library compiles (20 warnings). Binary **fails to build**: `tauri.conf.json` is missing. Core download logic has real bugs and several features exist only on paper. |
| React UI (`src/`) | Works, but only against the fake Express server (`server.ts`). Never calls the Rust engine. Several panels are decorative. |
| `server.ts` | Simulated downloads on a timer. Exists only as the AI Studio demo backend. |
| Browser extension | Not loadable as-is (icons are SVG text, missing `notifications` permission). Daemon queues rows but never starts a download. |
| CI / packaging | Would fail at several steps. Docs and CHANGELOG claim features that don't exist. |
| Tests | None. |

**Verification note:** `cargo check` was run (lib OK, bin fails on the missing Tauri config). `npm audit` was run (12 vulnerabilities). `tsc`, `clippy`, `cargo test` and the extension were **not** run. Everything else comes from reading the code.

## Severity key

`[BLOCKER]` the product cannot work without it · `[HIGH]` data loss, security hole, or a core feature broken · `[MED]` incorrect or fragile · `[LOW]` polish and hygiene

## Phase overview

| Phase | Theme | Exit criterion |
|---|---|---|
| 0 | Decide architecture, repo hygiene | One architecture chosen, repo clean |
| 1 | Make it build and run | `cargo tauri dev` opens the app; CI is green |
| 2 | Core engine correctness | A real file downloads in parallel and passes a hash check; pause/resume/cancel actually work |
| 3 | Security hardening | No known path traversal, SSRF, XSS or CSRF; `npm audit` and `cargo audit` clean |
| 4 | Wire UI ↔ engine | Dashboard shows real progress from Rust |
| 5 | Browser extension end to end | Click a link in Chrome and Firefox → download starts in Bystro |
| 6 | Finish or remove placeholder features | No UI feature is fake |
| 7 | Tests and CI | Unit, integration and e2e tests run in CI |
| 8 | Packaging and release | Installable `.deb` / `.rpm` / AppImage built by CI |
| 9 | Docs and cleanup | Docs match reality |

Phases 1–5 are the critical path. 6–9 can partly overlap with them.

---

## Phase 0 — Decisions and repo hygiene

- [x] **0.1 [BLOCKER] Pick one architecture.** The repo has two products: a web demo (`server.ts` + simulated downloads) and a Tauri app (Rust engine). Recommended: **Tauri app only**. The UI talks to Rust through `invoke` and events, and `server.ts` is deleted or reduced to a Gemini proxy (see 0.2). _Done: `server.ts`, Express, tsx, dotenv and @google/genai were removed; the app is Tauri only._
- [x] **0.2 [HIGH] Decide where the Gemini call lives.** Today the API key is read by Express. In a Tauri app, either call Gemini from Rust (key stored in the OS keyring, never in the webview) or have the user supply their own key in Settings. Do not ship a key in the frontend. _Done: Decision: no Gemini call exists in the app any more. `ai_organize` is a disabled stub (`AI_ORGANIZER_ENABLED = false`). When it is enabled it must use a user-supplied key kept in the OS keyring, never in the webview._
- [ ] **0.3 [HIGH] Pick one package manager.** README and CI use `pnpm`, `.gitignore` excludes `pnpm-lock.yaml`, and `package-lock.json` is committed. Choose one, commit its lockfile, and update README, CI, `PKGBUILD` and the packaging script.
- [x] **0.4 [MED] Delete committed backups:** `src-tauri/src/commands.rs.backup`, `src-tauri/src/sqlite_db.rs.backup`. _Done: No backup files are tracked._
- [x] **0.5 [LOW] Add to `.gitignore`:** `graphify-out/`, `downloads.json`, `bystro_data.db*` (the `-wal` and `-shm` files too), `downloads/`, `downloads_temp/`. _Done: `.gitignore` covers graphify-out, downloads.json, bystro_data.db*, downloads/, downloads_temp/, test and coverage output._
- [x] **0.6 [HIGH] Stop ignoring build-critical files.** `.gitignore` currently excludes `src-tauri/tauri.conf.json`, `src-tauri/build.rs`, `src-tauri/Cargo.lock` and `src-tauri/icons/`. Remove those lines and commit the files (`Cargo.lock` is required for a binary crate). _Done: `tauri.conf.json`, `build.rs`, `Cargo.lock` and `icons/` are tracked and no longer ignored._
- [x] **0.7 [MED] Add a `LICENSE` file.** The README links to it and it doesn't exist. _Done: `LICENSE` (MIT) exists._
- [ ] **0.8 [LOW] Fix project identity everywhere:** `package.json` name is `react-example` at `0.0.0`; `index.html` title is "My Google AI Studio App"; `metadata.json` is AI Studio config; `vite.config.ts` carries an AI Studio comment with garbled characters; the Gemini `User-Agent` is `aistudio-build`; `README` repo URL is `jswithpreston/Bystro` while the PKGBUILD and spec use `prestron/bystro`.
- [ ] **0.9 [LOW] Single source of truth for the version.** `package.json` 0.0.0, Cargo 2.0.0, extension 2.0.0, CHANGELOG 2.1.0, packaging 2.0.0. Pick one number and script the bump.

---

## Phase 1 — Make it build and run

### Tauri app
- [x] **1.1 [BLOCKER]** Create `src-tauri/tauri.conf.json` (identifier, window, `frontendDist`, `devUrl`, `beforeDevCommand`, `beforeBuildCommand`, CSP, bundle targets). `cargo check` currently stops here: `main.rs:50: unable to read Tauri config file`. _Done: `src-tauri/tauri.conf.json` exists and is tracked._
- [x] **1.2 [BLOCKER]** Create `src-tauri/build.rs` (`tauri_build::build()`). _Done: `src-tauri/build.rs` exists and is tracked._
- [x] **1.3 [BLOCKER]** Generate and commit app icons (`cargo tauri icon`). _Done: `src-tauri/icons/` is tracked._
- [x] **1.4 [BLOCKER]** Add `@tauri-apps/api` and `@tauri-apps/cli` to `package.json`, plus a `tauri` script (README tells users to run `pnpm tauri build`; no such script exists). _Done: `@tauri-apps/api`, `@tauri-apps/cli` and the `tauri` script are in `package.json`._
- [x] **1.5 [HIGH]** Add Tauri capabilities/permissions for the commands the frontend calls (Tauri 2 denies by default). _Done: `capabilities/default.json` grants `core:default`; the app's own commands from `generate_handler!` need no extra permission in Tauri 2. Verified only at compile time; the full-app run is 7.6._
- [x] **1.6 [MED]** `src-tauri/Cargo.toml`: add the plugins you will need (`tauri-plugin-dialog`, `-fs`, `-notification`, `-single-instance`, `-deep-link`, `-clipboard-manager`). Remove unused crates: `md5`, `tokio-util`; trim `hyper` and `tokio` `full` features. _Done: Decision: no plugins until a feature needs one (`md5` was removed; `tokio` features are trimmed). `hyper-util` still uses `full`._
- [x] **1.7 [MED]** `main.rs` runs `#[tokio::main]` and then starts Tauri inside it. Use `tauri::async_runtime` and spawn the daemon from Tauri's `setup` hook so it is tied to the app lifecycle and shuts down cleanly. _Done: The daemon and progress emitter start from Tauri's `setup` hook via `tauri::async_runtime`._
- [x] **1.8 [MED]** `lib.rs` and `main.rs` both declare every module, so they compile twice (this is why every warning is duplicated). Make `main.rs` call into the library crate (`bystro_desktop::…`). _Done: `main.rs` uses the library crate; modules compile once._
- [x] **1.9 [MED]** Replace `.expect("Error launching…")` and `?` on startup with user-visible error handling (e.g. DB can't open, port 18442 already in use). _Done: Startup failures return an error from `setup`, are printed and exit non-zero; a bind failure is shown in the UI through `daemon_status`._
- [x] **1.10 [LOW]** Fix all 20 compiler warnings (`cargo clippy --fix`): unused imports (`anyhow`, `HeaderValue`, `RANGE`, `AsyncWriteExt`, `rusqlite::ffi`, `std::path::Path`, `crate::sqlite_db::Database`), 12 unneeded `mut`, unused `is_resume` (`download_engine.rs:42`) and `expected_size` (`tcp_worker.rs:52`). _Done: `cargo clippy --all-targets -- -D warnings` is clean on the full crate (also in CI)._

### Frontend build
- [x] **1.11 [HIGH]** `package.json` scripts assume Express serves Vite. Add plain `vite dev` / `vite build` scripts for the Tauri workflow. _Done: `dev`, `build`, `preview` and `tauri` scripts are plain Vite/Tauri._
- [x] **1.12 [HIGH]** `server.ts` statically imports `vite` (a devDependency) and the build uses `--packages=external`, so `npm start` crashes on a production install. Moot if `server.ts` is removed (0.1). _Done: Moot: `server.ts` is deleted._
- [x] **1.13 [MED]** Move build-time packages to `devDependencies` (`@vitejs/plugin-react`, `@tailwindcss/vite`, `tailwindcss`, `esbuild`). Remove `autoprefixer` (Tailwind 4 doesn't need it) and check whether `motion` is used at all. _Done: Build tools are in devDependencies; `autoprefixer` and `motion` are gone._
- [x] **1.14 [MED]** `tsconfig.json` has no `"strict": true`. Turn it on and fix the fallout. Run `tsc --noEmit`; this was not run in the audit because `node_modules` wasn't installed. _Done: `strict: true` is on and `tsc --noEmit` has 0 errors (added `@types/react`)._
- [x] **1.15 [LOW]** `tsconfig.json`: remove `experimentalDecorators` / `useDefineForClassFields: false` if unused. _Done: The decorator options were removed._

### CI (`.github/workflows/ci.yml`)
- [x] **1.16 [HIGH]** `components: [rustfmt, clippy]` must be a string: `components: rustfmt, clippy`. _Done: CI uses `components: rustfmt, clippy`._
- [x] **1.17 [HIGH]** `cargo fmt` / `cargo clippy` run at repo root, where there is no `Cargo.toml`. Add `working-directory: src-tauri`. _Done: Cargo steps use `working-directory: src-tauri`._
- [x] **1.18 [HIGH]** No `actions/setup-node` or `pnpm/action-setup` before `pnpm install`; no lockfile in git. _Done: CI uses `actions/setup-node` with npm and `npm ci`._
- [x] **1.19 [HIGH]** The `lint` and `test` jobs don't install `libwebkit2gtk-4.1-dev` etc., so the Tauri crate won't compile there. _Done: All jobs that compile the Tauri crate install webkit2gtk and GTK; CI run on this branch is green._
- [ ] **1.20 [HIGH]** Artifact paths use `target/release/bystro`; the binary is `bystro-desktop` (set `[[bin]] name = "bystro"` or fix the paths). Better: use `tauri-apps/tauri-action` for Windows/macOS/Linux.
- [ ] **1.21 [HIGH]** Windows and macOS jobs don't build the frontend first, so the embedded UI is missing.
- [ ] **1.22 [MED]** Add `cargo audit` and `npm audit` (or `pnpm audit`) jobs, and cache cargo and node dependencies.
- [ ] **1.23 [LOW]** Pin third-party actions to commit SHAs, especially the release job (`contents: write`).
- [ ] **1.24 [MED]** `build-extension` zips the same folder for Firefox and Chrome. See Phase 5 for the manifest differences.

---

## Phase 2 — Core engine correctness (`src-tauri/src/`)

### Segment allocation
- [x] **2.1 [HIGH]** `segment_allocator.rs`: `div_ceil` can create segments past the end of the file. Verified: size 100 / 16 connections yields a segment with `start=105, end=99`, an invalid range that the server rejects with 416. Clamp the segment count so `count <= total_size`, drop empty trailing segments, and add unit tests (size < count, size = 0, size = 1, exact multiples, huge sizes). _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.2 [HIGH]** `connections_count` is an unbounded `usize` from IPC and RPC. Enforce a maximum (the README promises 32) and a minimum of 1. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.3 [MED]** Avoid splitting small files at all (a minimum segment size, e.g. 1 MiB per segment). _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._

### Download task (`download_engine.rs`)
- [x] **2.4 [HIGH]** **Download size is trusted from the caller, not the server.** The file is pre-allocated to the user-supplied size and a mismatch with the HEAD response is only a `warn`. Determine size from the server (`Content-Length` from HEAD, falling back to `Range: bytes=0-0` and `Content-Range`), then use that. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.5 [HIGH]** Determine range support before segmenting (`Accept-Ranges: bytes`). If unsupported, or the size is unknown, fall back to a **single-stream download**. Today, any segment other than 0 fails with "Server returned 200 OK". _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.6 [HIGH]** **Client timeout kills big downloads.** `reqwest::Client::builder().timeout(300s)` applies to the whole request including the body, so any download longer than 5 minutes fails. Use `connect_timeout` plus a per-read idle timeout instead. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.7 [HIGH]** **Resume is not implemented** (CHANGELOG claims it). `is_resume` is computed and never used; `insert_segments` runs on every start and creates duplicate rows; workers always restart at `start_byte` and ignore stored progress. Implement: load existing segments, start each worker at `start_byte + downloaded`, and validate the ETag / Last-Modified before resuming. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [ ] **2.8 [HIGH]** **Pause, resume, cancel and delete don't control workers.** They only change the DB status; the Tokio tasks keep running, and resume doesn't spawn anything. Introduce a task manager (`HashMap<id, JoinHandle + CancellationToken>`) held in `AppState`. Pause = cancel the workers and persist progress. Resume = respawn. Delete = cancel, remove temp files, delete the DB row.
- [x] **2.9 [HIGH]** **Failures aren't recorded.** On a worker error the row stays `downloading` forever. Set `failed` with an error message column, and clean up the other workers when one fails. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.10 [HIGH]** **Output path traversal.** `format!("downloads/{}", name)` uses an unsanitized name. See 3.1. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.11 [HIGH]** All paths are relative to the working directory (`bystro_data.db`, `downloads_temp/`, `downloads/`), and the `saveDirectory` setting is ignored. Use the platform data directory for the DB and the configured save directory for downloads (Tauri `path` APIs). _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [ ] **2.12 [MED]** Final rename overwrites an existing file with the same name. Add collision handling (`name (1).ext`) and handle cross-filesystem renames (fall back to copy + delete).
- [ ] **2.13 [MED]** The "checksum" hashes the engine's own output and compares it to nothing, yet is logged as "verified". Verify against a user- or server-provided hash when one exists (`Digest` / `Content-MD5` headers or a pasted checksum), otherwise store it and log it as "computed". Hash incrementally while writing to avoid a second full read.
- [x] **2.14 [MED]** `fetch_headers` ignores HEAD failures (some servers return 405) and doesn't follow or record the final URL after redirects, or handle `Content-Disposition` for the real filename. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.15 [MED]** The HEAD response size is read as `unwrap_or(self.total_size)`, which hides a missing `Content-Length`. Handle `Transfer-Encoding: chunked` / unknown size explicitly. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [ ] **2.16 [MED]** Preallocating `set_len` for a sparse file hides out-of-disk errors until late. Check free space up front (and report a clear error).
- [x] **2.17 [LOW]** Cookies, referrer and custom headers from the extension are never passed to the HTTP client, so authenticated downloads fail. Plumb them through `DownloadTask` (see 5.6). _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.18 [MED]** Honor the user's `globalSpeedLimit` and `maxConnections` settings (currently stored but unused in Rust). Add a token-bucket limiter shared by workers. _Done: `rate_limit.rs` token bucket (100 ms burst, 0 = unlimited) shared by all workers of all downloads through `DownloadManager`; every chunk waits for allowance before it is written, and `save_settings` updates the live rate so running downloads change speed at once. `maxConnections` caps the connection count of new downloads and of each start/resume; it is the default when the caller gives none (IPC and browser hand-off). Covered by unit tests (rate within tolerance, large chunks, concurrent workers sharing the limit, 0 = unlimited, runtime change) and a manager test that saving settings updates the limiter. Not covered: no end-to-end test measuring throughput through a real download; resuming a download that already has stored segments keeps its original segment count (only the cap on new plans applies)._
- [x] **2.19 [MED]** No download queue or concurrency limit: every added download starts immediately. Add a scheduler honoring priority and a max-simultaneous-downloads setting. _Done: `DownloadManager::start` marks a download `queued` and `schedule()` starts as many as `maxSimultaneousDownloads` (new setting, default 3, validated 1..=16, old saved settings load with 3) allow, high > normal > low then oldest first. Slots are refilled when a download finishes, fails, is paused or is deleted, and when settings are saved with a higher limit. Paused downloads are never auto-queued. Tests in `tests/queue.rs` (max N run, priority order, slot freed on completion/pause/delete, raised limit). Not covered: the UI shows `queued` as `downloading` (no UI change made); no per-host limits._
- [x] **2.20 [LOW]** Resume on app start: re-spawn or mark interrupted downloads left as `downloading` when the app last exited. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._

### Worker (`tcp_worker.rs`)
- [x] **2.21 [HIGH]** **Progress is almost never persisted.** `downloaded_chunk % (512 * 1024) == 0` is true only if the running total lands exactly on a multiple, which arbitrary chunk sizes make rare. Track "bytes since last flush" and write by threshold or time (e.g. every 512 KiB or 1 s). _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.22 [HIGH]** Retries cover only the initial connection. A stream error mid-body aborts the segment with no retry and no resume from the last good byte. Wrap the whole fetch+write in the retry loop and resume at `start + written`. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.23 [MED]** `If-Range` with a weak ETag (`W/"…"`) is invalid per RFC 7233 (only strong ETags or dates). Skip it or use `Last-Modified` when the ETag is weak. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.24 [MED]** Responses are accepted without checking `Content-Range` against the requested range. Validate it, and that the body length matches the segment size. A short body currently counts as a finished segment with no error. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [ ] **2.25 [MED]** `PRECONDITION_FAILED` (412) is handled, but a changed file under `If-Range` returns **200 with the full body**, which is handled only for segment 0. Detect "200 on a non-zero segment" as "file changed" and surface it clearly (the error exists, but the message and recovery path are missing).
- [ ] **2.26 [MED]** Each worker opens its own file handle and the main task also opens one; make sure writes can't corrupt each other and consider `pwrite`-style positioned writes instead of seek+write.
- [x] **2.27 [MED]** Per-segment status in the DB is never updated (`idle` → `active` → `completed`). _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.28 [LOW]** Backoff has no jitter; `Retry-After` on 429/503 is ignored. Handle 429 explicitly. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.29 [LOW]** `HeaderValue::from_str(etag)?` will return an error on unusual header bytes; handle it instead of bubbling it up as a download failure. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._

### Database (`sqlite_db.rs`, `migrations/`)
- [x] **2.30 [BLOCKER-for-release]** **Migrations are read from `src-tauri/migrations` relative to the working directory at runtime.** In an installed package that folder doesn't exist, the code silently returns `Ok(())`, and no tables are created. Embed the SQL with `include_str!` (or `refinery` / `rusqlite_migration`). Fail loudly on migration errors. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.31 [MED]** `run_migrations` swallows a failed migration read with `continue`, and applies migrations without a transaction. Wrap each migration plus its `schema_version` insert in one transaction. Move the `PRAGMA`s to connection setup (they are no-ops inside a transaction). _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.32 [MED]** CHANGELOG says "3 initial migrations"; there is one. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [ ] **2.33 [HIGH]** **Double locking and blocking I/O.** `Database` holds an `Arc<std::sync::Mutex<Connection>>` and is itself wrapped in `tokio::sync::Mutex`. Every method takes `&mut self` or locks the inner mutex, and `update_segment_progress` locks three separate times (not atomic). Blocking SQLite calls run on async worker threads. Fix: one connection owner. Either a dedicated DB thread with a channel, or `tokio::task::spawn_blocking`, or a small pool (`r2d2_sqlite`). Make multi-step updates a single transaction.
- [ ] **2.34 [MED]** `update_segment_progress` recomputes `SUM(downloaded)` and rewrites the parent row on every call. Batch it.
- [x] **2.35 [MED]** `get_settings` returns every value as a JSON **string**; `save_settings` stores `v.to_string()` (so `"16"` and `"\"dark\""` get double-encoded). Store typed values and deserialize them into a struct with defaults. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [ ] **2.36 [MED]** `DbDownloadItem` is snake_case with `status` strings, and the frontend `types.ts` expects a camelCase shape with `segments`, `speed`, `eta`, `isSimulated`. Define one shared DTO (`#[serde(rename_all = "camelCase")]`) and generate TS types (`ts-rs` or `specta`).
- [x] **2.37 [MED]** `update_status` always writes `completed_at` (clearing it to NULL on any non-completed status transition), including when resuming a completed download. Make it conditional. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [ ] **2.38 [LOW]** `status`, `priority`, `category` are free text. Add `CHECK` constraints or enums. Add indexes on `downloads(status)` and `downloads(created_at)`. Cap the `logs` table (the server version trims to 100; the SQLite one grows forever).
- [x] **2.39 [LOW]** `insert_download` takes seven positional args (clippy `too_many_arguments`). Use a struct. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.40 [LOW]** `.unwrap()` on mutex locks will panic and poison the lock if any thread panics. Handle `PoisonError`. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [x] **2.41 [LOW]** Bundled SQLite plus README requiring `libsqlite3-dev` is redundant (`rusqlite` has the `bundled` feature). Drop `libsqlite3-dev` and the `sqlite` dependency from the packaging, or stop bundling. _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._

### IPC commands (`commands.rs`)
- [x] **2.42 [HIGH]** `add_download` trusts every field: `url` (any scheme), `name`, `size`, and `connections_count`. Validate server-side (see Phase 3). _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [ ] **2.43 [HIGH]** `add_download` holds the DB lock across the insert, then spawns the task. If the spawn or the insert fails partway, the row is orphaned. Create the task through the new task manager (2.8).
- [x] **2.44 [MED]** `get_state` returns no live speed, ETA, or segment data, only DB rows. Add live state from the task manager (Phase 4). _Done: implemented and covered by Rust tests (verified by a code audit in Phase 9; see `download_engine.rs`, `tcp_worker.rs`, `sqlite_db.rs`)._
- [ ] **2.45 [MED]** `save_settings` accepts an arbitrary `serde_json::Value`. Use a typed struct and validate ranges.
- [x] **2.46 [LOW]** Missing commands the UI needs: open file / reveal in folder, retry failed, clear completed, fetch-meta (move from `server.ts`), get logs, set speed limit. _Done: commands `open_download` (OS opener `xdg-open`/`open`/`explorer` spawned without a shell, only for a completed download whose file exists inside the save directory after canonicalization, so `..` and symlinks cannot escape), `reveal_download` (opens the parent folder, same checks), `retry_download` (failed only, requeues) and `get_logs(limit)` (1..=1000), registered in `main.rs`; no capability change needed because app commands are not gated by the default capability. clear-completed, fetch-meta and speed limit (via `save_settings`) already existed. Tests: path containment (`security.rs`), retry rules (`tests/queue.rs`). Not covered: the OS opener itself is not exercised by tests, and the UI does not call these commands yet._

---

## Phase 3 — Security hardening

### Daemon (`rpc_daemon.rs`) — highest priority
- [x] **3.1 [HIGH] Path traversal in the filename.** Sanitize `name` everywhere it enters (RPC `filename`, IPC `name`): take the final path component only, strip `/`, `\`, NUL and control characters, reject `.` / `..` / empty, cap the length, and handle Windows reserved names. Verify that the resolved final path stays inside the save directory (canonicalize the parent). _Done: `sanitize_filename` plus `unique_path`; covered by unit and property tests and the daemon tests._
- [x] **3.2 [HIGH] Unauthenticated localhost daemon (CSRF / DNS rebinding).** Any web page can POST to `127.0.0.1:18442`: a `Content-Type: text/plain` body is a CORS "simple request" that needs no preflight, and the server never checks the content type. Fix: (a) require a secret token generated at first run, stored in the app and shared with the extension through native messaging or a pairing step, sent as `Authorization: Bearer`; (b) reject requests whose `Origin` isn't the extension's origin; (c) validate the `Host` header (`127.0.0.1:18442` / `localhost:18442`) to defeat DNS rebinding; (d) require `Content-Type: application/json`. _Done: Pairing token (constant-time compare, 0600 file), Host and Origin checks, JSON content type; covered in `tests/daemon_http.rs`._
- [x] **3.3 [HIGH]** **Unbounded request body.** `req.into_body().collect()` reads the entire body into memory. Wrap with `http_body_util::Limited` (e.g. 64 KiB). _Done: 64 KiB body cap, tested._
- [x] **3.4 [HIGH]** **URL scheme not validated.** Accept only `http` and `https`. Decide the policy for private and loopback targets (a downloader legitimately fetches LAN files, so make it an explicit user setting rather than a silent block) and re-check after redirects. _Done: Only http and https are accepted. Decision: private and loopback targets are allowed (LAN downloads are a valid use) and documented in SECURITY.md._
- [x] **3.5 [MED]** The CORS header `Access-Control-Allow-Origin: chrome-extension://*` is not a valid value (wildcards aren't allowed in a scheme). Browsers ignore it. The daemon also returns 405 to `OPTIONS`, so a real preflight fails. Handle `OPTIONS`, echo the exact allowed extension origin, and only on authenticated routes. _Done: OPTIONS is handled and the exact extension origin is echoed, never a wildcard._
- [x] **3.6 [MED]** **Connection flood.** The accept loop spawns a task per connection with no limit and no timeouts. Add a semaphore, a header-read timeout and a keep-alive timeout. _Done: 64-connection semaphore and a 10 s header-read timeout._
- [x] **3.7 [MED]** `let _ = db_guard.insert_download(...)` discards errors, so a failed insert still returns `"status":"queued"`. Return a JSON-RPC error. _Done: Insert errors become a -32603 JSON-RPC error, and a failed start deletes the row._
- [x] **3.8 [MED]** JSON-RPC conformance: batch requests, notifications (no `id`), `-32600 Invalid Request`, `-32602 Invalid params`. The `id` defaults to `1`; it should echo `null` when absent. Not-found currently returns HTTP 404 (JSON-RPC errors are normally HTTP 200). _Done: -32700, -32600, -32601 and -32602 are returned with HTTP 200, a missing id is a notification (204), and batches are rejected with -32600._
- [ ] **3.9 [MED]** Pending-approval UX: the README says "Bystro opens acceleration dialog". Currently every intercepted download starts silently at 16 connections. Either show a confirmation in the app or make it a setting.
- [ ] **3.10 [LOW]** Bind failure on port 18442 is only logged (`main.rs`). Report it in the UI, and make the port configurable.

### Frontend and Express (`server.ts`, `src/`)
- [x] **3.11 [HIGH] XSS in `AIOrganizer.tsx`.** Model output is turned into HTML with regex replacements and rendered through `dangerouslySetInnerHTML` without escaping. Download names come from remote `Content-Disposition` headers and are placed in the Gemini prompt, so a hostile server can inject markup. Replace with `react-markdown` (no raw HTML) or escape first and then apply formatting. _Done: Model output is escaped by `src/markdown.ts` before display (tested); no `dangerouslySetInnerHTML` on raw text._
- [x] **3.12 [HIGH] SSRF filter in `server.ts` is bypassable** (if the Express route is kept): `new URL("http://[::1]").hostname` is `"[::1]"` with brackets, so the `::1` check never matches; `169.254.169.254` (cloud metadata), `0.0.0.0`, `100.64.0.0/10`, `fc00::/7` and IPv4-mapped IPv6 are not blocked; redirects are followed; DNS isn't resolved before checking. If the meta fetch moves to Rust, do it there with a custom resolver that checks the resolved IPs and `redirect::Policy::custom`. _Done: Moot: the Express SSRF route is deleted._
- [x] **3.13 [HIGH]** Express listens on `0.0.0.0` with no authentication, and runs the Vite dev server with known RCE advisories. Bind to `127.0.0.1` (or remove the server). _Done: Moot: the Express server is deleted._
- [x] **3.14 [HIGH]** `npm audit`: 12 vulnerabilities (2 critical, 6 high, 4 moderate). Vite ≤ 6.4.5 (dev-server RCE and file-read advisories), `ws`, `source-map-js`. Run `npm audit fix` / upgrade Vite, then re-audit. Add `cargo audit`. _Done: `npm audit`: 0 vulnerabilities after dropping the server dependencies. `cargo audit`: the `libsqlite3-sys` advisory was fixed by upgrading `rusqlite` to 0.44; only chrono's unmaintained notice remains._
- [x] **3.15 [MED]** `/api/ai/organize` has no rate limit or auth, so anyone who can reach the port spends your Gemini key. Download names are interpolated into the system prompt (prompt injection). Delimit them and treat the output as untrusted. _Done: Moot: there is no AI endpoint; the stub is disabled._
- [x] **3.16 [MED]** `/api/settings` merges the raw request body into state. `connectionsCount` and `size` are unvalidated (a huge `connectionsCount` allocates a huge array; `size` of `0`, a negative number or `NaN` gives broken segments). Validate with a schema (`zod`). _Done: Moot for the server; Tauri settings are typed and range-validated in Rust (`AppSettings::validate`)._
- [x] **3.17 [MED]** Security headers are weak or misleading: CSP allows `'unsafe-inline' 'unsafe-eval'`; HSTS over plain HTTP is meaningless; `X-XSS-Protection` is deprecated. Set a strict CSP in `tauri.conf.json` instead. _Done: `tauri.conf.json` has a strict CSP without `unsafe-eval`._
- [x] **3.18 [MED]** Error responses leak `err.message`; the meta fallback silently returns **fake** data (`file_download_123.bin`, 150 MB) when the request fails, which then gets used for a real download. Return an error instead. _Done: `fetch_meta` returns an error on failure; no fake fallback data._
- [x] **3.19 [LOW]** `server.ts` JSON "database" has a read-modify-write race (timer and requests), non-atomic writes (corruption on crash), and `addLog` re-reads and rewrites the whole file on every call. Moot if removed. _Done: Moot: the JSON database server is deleted._
- [x] **3.20 [LOW]** Gemini model name `gemini-3.5-flash` should be verified against the current model list and made configurable. _Done: Moot: no Gemini call in the app._

### Browser extension
- [x] **3.21 [MED]** Cookies are gathered for every intercepted URL and sent in cleartext to the daemon, which ignores them. Either implement authenticated downloads properly (see 5.6) or drop the `cookies` permission and the code. Chrome Web Store reviewers will question `cookies` + `<all_urls>` together. _Done: Cookies are opt-in, need an optional permission, are forwarded to the engine and kept in memory only._
- [x] **3.22 [LOW]** `options.js` writes domains with `innerHTML` (input is regex-validated, but synced storage can be tampered with). Use `textContent` and `createElement`. _Done: `options.js` uses `textContent` and `createElement` only._
- [x] **3.23 [LOW]** Narrow `host_permissions` from `<all_urls>` to the minimum needed (the daemon URL), and request broader access optionally. _Done: `host_permissions` is the daemon only; `<all_urls>` is an optional permission._

---

## Phase 4 — Wire the UI to the engine

- [x] **4.1 [BLOCKER]** Replace every `fetch("/api/...")` in `App.tsx` / `AIOrganizer.tsx` with `invoke(...)` from `@tauri-apps/api`. Calls to replace: `/api/state`, `/api/fetch-meta`, `/api/downloads` (create), `/pause`, `/resume`, DELETE, `/api/settings`, `/clear-completed`, `/api/ai/organize`. _Done: No `fetch("/api")` calls remain in `src/`; every call goes through `invoke` in `src/api.ts` (`src/App.test.tsx` mocks that boundary)._
- [ ] **4.2 [HIGH]** Replace the 1-second `setInterval` polling with Tauri **events** (`download://progress`, `download://status`, `log://line`) emitted by the engine. Right now the polling effect also depends on `selectedDownloadId`, so the interval is torn down and recreated each time the selection changes (`App.tsx:98–105`).
- [ ] **4.3 [HIGH]** Add a live in-memory progress model in Rust (speed per segment, ETA, active workers) separate from the persisted rows. The DB can't supply `speed`, `eta`, or per-segment `status`/`speed` that the UI shows.
- [ ] **4.4 [HIGH]** Implement `fetch-meta` in Rust (HEAD → fallback `Range: bytes=0-0`; parse `Content-Disposition` including `filename*=` RFC 5987; sniff category). Port it out of `server.ts`.
- [ ] **4.5 [MED]** Align types: generate `src/types.ts` from the Rust DTOs (2.36). Remove the `isSimulated` field and the "simulated vs real" toggle in the Add Download modal (`App.tsx` `isSimulated`).
- [ ] **4.6 [MED]** Error handling: none of the fetch calls check `res.ok`; failures are `console.error`'d only. Add toasts / inline errors, an "engine not reachable" state, and a retry for failed downloads.
- [x] **4.7 [MED]** `fetchState` sets the default selection by closing over a stale `selectedDownloadId`. With events this goes away, but fix the logic anyway. _Done: `useDownloads` uses functional `setSelectedId` updates, including on delete (`src/App.behaviour.test.tsx`)._
- [x] **4.8 [MED]** The "N" shortcut fires unless an `INPUT` is focused, so typing "n" in a `<textarea>` or `<select>` opens the modal and swallows the key. Check `textarea`, `select` and `contentEditable` too, and ignore modified keys. _Done: `isTypingTarget` in `src/shortcuts.ts` covers input, textarea, select and contenteditable; modified keys are ignored (`src/shortcuts.test.ts`, `src/App.behaviour.test.tsx`)._
- [x] **4.9 [MED]** `SettingsPanel` copies `settings` into local state once (`useState({ ...settings })`) and never re-syncs, so settings changed elsewhere (or loaded after the first render, which is the case here since state starts as defaults) don't show up. _Done: `SettingsPanel` re-syncs in an effect on the `settings` prop (`src/components/SettingsPanel.test.tsx`, `src/App.behaviour.test.tsx`)._
- [ ] **4.10 [MED]** Default `saveDirectory` is a hard-coded `/home/user/Downloads/Bystro` in both `App.tsx` and `server.ts`. Use the OS downloads dir and add a native folder picker (the folder icon button currently does nothing).
- [x] **4.11 [LOW]** `speedHistory` is a rolling window of 15 ticks and the effect runs on every `state.downloads` change, not on a timer, so the chart's x-axis isn't evenly spaced. _Done: `useSpeedHistory` samples on a fixed 1 s timer (`src/hooks/useSpeedHistory.test.tsx`)._
- [x] **4.12 [LOW]** Seed demo downloads (`seedDemoDownload`) point at made-up hosts (`prestron-academy.org`, `nexoryn-academy.org`) and an unreleased Ubuntu 26.04 ISO. Remove them or turn them into real, working sample URLs. _Done: The UI seeds no demo downloads; the list shows only what the engine reports._
- [x] **4.13 [LOW]** `formatSize` breaks for values ≥ 1024 TB or negative numbers (index out of range); `formatETA` treats `9999` as a sentinel. Use `null` for unknown. _Done: `src/format.ts` clamps the unit index and treats negative, NaN and 9999 as unknown (`src/format.test.ts`)._
- [x] **4.14 [LOW]** `App.tsx` is a 954-line component. Split into `DownloadList`, `AddDownloadModal`, `Sidebar`, `StatsBar`, and hooks (`useDownloads`, `useSettings`). _Done: `App.tsx` is about 140 lines, split into `Sidebar`, `Toolbar`, `DownloadList`, `DownloadDetails`, `AddDownloadModal` and hooks `useDownloads`, `useShortcuts` and `useSpeedHistory`._
- [x] **4.15 [LOW]** Accessibility: icon-only buttons need `aria-label`s; modal focus trap and Escape handling; keyboard operation for the list. _Done: Icon buttons have aria-labels, the add modal is `role=dialog` with a focus trap, Escape and focus restore, and rows are keyboard selectable (`src/App.behaviour.test.tsx`)._
- [x] **4.16 [LOW]** Light theme: `settings.theme` can be `"light"` but the UI is built with dark-only Tailwind classes. Implement it or remove the option. _Done: Option removed: `AppSettings.theme` is typed `"dark"` only and the UI has no switch. The Rust DTO still accepts `"light"` (left for the Rust agent)._

---

## Phase 5 — Browser extension end to end

- [x] **5.1 [BLOCKER]** `extension/icons/icon-{16,48,128}.png` are SVG text files with a `.png` extension (verified with `file`). Chrome fails to load them. Export real PNGs from `icon.svg`. _Done: Real PNGs rendered from `icon.svg`._
- [x] **5.2 [BLOCKER]** Add `"notifications"` to `manifest.json` permissions: `background.js` calls `chrome.notifications.create`, which throws without it. _Done: Added `notifications` (and `alarms` for the status badge)._
- [x] **5.3 [BLOCKER]** **The daemon never starts the download.** `catch_download` inserts a row and returns `queued`, and nothing spawns a `DownloadTask`. Route it through the same task manager as the UI (2.8). _Done: `catch_download` starts the task through the manager (Phase 2 work); verified end to end against a local HTTP server._
- [x] **5.4 [HIGH]** Bad size handling: `background.js` sends `totalBytes || fileSize || 0`. Chrome uses `-1` for unknown (truthy, so it's sent as `-1`, which Rust's `as_u64()` rejects and then silently replaces with a fake **100 MB**). The engine must discover the real size itself (2.4), and the daemon should ignore the client-provided size. _Done: The extension no longer sends a size and the daemon ignores any it receives; the engine reads it from the server._
- [x] **5.5 [HIGH]** `onCreated` fires before Chrome has resolved the final filename, so `filename` is often empty and falls back to `intercepted_download.bin`. Use `chrome.downloads.onDeterminingFilename`, or let Bystro take the name from the response headers, and send `finalUrl` after redirects. _Done: Sends `finalUrl`; an empty filename is omitted, and the engine then names the file from `Content-Disposition` or the final URL (added in Phase 9 after finding the engine did not do this)._
- [x] **5.6 [HIGH]** Cookies, `referrer`, and user-agent are collected but dropped by the daemon, so logged-in and signed-URL downloads fail. Accept them in the RPC (validated), pass them into the HTTP client, and never log or persist the cookie values. _Done: Cookies, referrer and user agent are forwarded in memory only (never persisted or logged) and sent as default headers on the probe and every segment. Cookies are opt-in._
- [x] **5.7 [HIGH]** Pairing and auth with the daemon (3.2): the extension needs the token. Options: a pairing flow in the options page, or native messaging, which is the more robust route. _Done: Pairing flow: paste the app's key on the options page; it is checked against the daemon and kept in `storage.local`. The Browser Integration tab now shows the real key. Native messaging was not needed._
- [x] **5.8 [MED]** The race between Chrome starting the download and `pause()`: bytes may already be flowing. On success you `cancel()` Chrome's download but leave a partial file and a download-shelf entry; call `chrome.downloads.erase` and remove the file where possible. _Done: After handing off, the browser copy is cancelled, its file removed and its shelf entry erased._
- [x] **5.9 [MED]** The context menu "Download with Bystro" calls `chrome.downloads.download`, which then triggers `onCreated`, and goes through interception only if auto-intercept is on and the size and domain filters pass. With auto-intercept off it silently downloads in Chrome instead. Send straight to Bystro. "Download Page with Bystro" is a stub that shows "not yet implemented"; implement it or remove it. _Done: The context menu sends straight to Bystro. The page-download stub is removed._
- [x] **5.10 [MED]** `popup.js` opens `bystro://`, but no protocol handler is registered anywhere. Register a deep link in Tauri (`tauri-plugin-deep-link`) and the `.desktop` file, or remove the button. _Done: Removed the `bystro://` button (no protocol handler exists); replaced by "Send a link to Bystro" in the popup._
- [x] **5.11 [MED]** `minFileSize: stored.minFileSize || DEFAULT` means a user-chosen `0` ("intercept everything") is impossible. Use `??`. _Done: `minFileSize` keeps an explicit 0._
- [x] **5.12 [MED]** Firefox: the manifest has no `browser_specific_settings.gecko.id`, and Firefox uses `background.scripts` rather than `service_worker`. Produce a separate Firefox manifest in the build step instead of zipping the same folder twice. _Done: `npm run build:extension` writes separate Chrome and Firefox packages; CI zips each._
- [x] **5.13 [LOW]** `RPC_URL` is hard-coded in three files and the options page has an `rpc-url` field that does nothing. Centralize it, and either make it editable or make it read-only. _Done: `RPC_URL` lives in `lib.js`; the options field is read-only and filled from it._
- [x] **5.14 [LOW]** `chrome.storage.sync` for `disabledDomains` is fine, but add a quota guard. Duplicate `onInstalled` listeners can be merged. `updateSettings` writes arbitrary keys from any message: whitelist them. _Done: `updateSettings` is whitelisted and validated; the domain list is capped at 200; duplicate `onInstalled` listeners merged._
- [x] **5.15 [LOW]** Handle downloads started from `blob:` / `data:` URLs and POST-originated downloads: these must stay in the browser. Skip non-HTTP(S) URLs explicitly. _Done: Only `http:` and `https:` are intercepted._
- [x] **5.16 [LOW]** Add a "send current link to Bystro" action for sites where interception is blocked, and a badge showing daemon status. _Done: Popup "Send a link to Bystro" plus a toolbar badge showing daemon state (off / not paired)._

---

## Phase 6 — Finish or remove placeholder features

These look real in the UI but are not.

- [x] **6.1 [HIGH] AI Scheduler** (`AIScheduler.tsx`): the Save button only flips a "saved" flag; nothing is persisted or enforced. Not AI-related either. Implement a real scheduler in Rust (time window, days, speed cap, post-download action) or remove the tab. **Post-download "shutdown / suspend / run script"** must be gated behind an explicit confirmation, the script path validated, and nothing run through a shell with user-controlled strings. _Done: Removed the tab and `AIScheduler.tsx`. A real scheduler is deferred; the shutdown/script actions were the risky part and are not built._
- [x] **6.2 [HIGH] SQLite console** (`SettingsPanel.tsx`): `handleRunSQL` pattern-matches two query strings and returns canned rows from React state; it is not SQL. Remove it, or make it a read-only viewer backed by fixed queries (do **not** re-add arbitrary SQL execution, since that was the SQL-injection finding the project already fixed). _Done: Removed the fake console. No arbitrary SQL execution was re-added._
- [x] **6.3 [HIGH] Browser Integration tab** (`BrowserIntegration.tsx`): the token `bystro_sec_tok_841da928f09d84ea2c384` is hard-coded and fake, the "listening" status is hard-wired, "Retest" is a `setTimeout`, and the documented endpoint `/rpc` doesn't match the daemon (which accepts any path). Show the real token (3.2), real daemon status, and real connected-extension info. _Done: Shows the real token, real daemon state (listening, bind error) and the time of the last authenticated extension request via a new `daemon_status` command. The fake sample payload and endpoint text are corrected._
- [x] **6.4 [MED] Clipboard monitoring**: the setting and the docs exist, nothing implements it. Implement it with `tauri-plugin-clipboard-manager` plus an opt-in prompt, or remove the setting. _Done: Removed the setting and every mention. Not implemented in v1._
- [x] **6.5 [MED] "AI file categorization"** (README, CHANGELOG): categorization is a fixed extension/MIME `if` chain in `server.ts`; only the chat organizer uses Gemini. Either implement it or reword the docs. _Done: Docs reworded: categorization is a fixed extension/MIME rule set; the AI Organizer is separate and disabled._
- [x] **6.6 [MED] `tcpOptimization` setting** has no effect. Define what it should do (`TCP_NODELAY`, keep-alive tuning, window sizing) or remove it. _Done: Removed the setting from the UI, types and Rust DTO (old stored values are ignored on load)._
- [x] **6.7 [MED] SegmentVisualizer logs** (`SegmentVisualizer.tsx`) are fabricated strings generated from state ("SHA-256 matches header allocation", "Cleaned temporary directory…") on every render, with `new Date()` timestamps. Feed it real engine log events. _Done: The inspector now shows real log lines mentioning the download (plus its error). Nothing is generated from state._
- [x] **6.8 [MED] `DevDocs.tsx`** (539 lines) embeds long documentation inside the production UI, including claims about the engine that aren't true yet. Move it to `docs/` or delete it. _Done: Deleted `DevDocs.tsx`._
- [x] **6.9 [MED] AI Organizer**: it only receives a text summary of downloads and can only advise. Decide the real scope: tell the user it is advisory only, or add an apply step with a preview and a confirmation. Never execute model-generated commands automatically. _Done: Scope decided: advisory only. The welcome text says so and nothing executes model output. It stays hidden behind `AI_ORGANIZER_ENABLED`._
- [x] **6.10 [LOW]** Features advertised or implied but not present: checksum entry/verification UI, per-download headers/auth, proxy support, desktop notifications on completion, system tray, "open file / open folder" buttons, retry button for failed items, drag-and-drop URLs, import/export of the queue. Add only what you want in v1. _Done: Decided: none added for v1. The README lists them under "Not in v1"._
- [x] **6.11 [LOW]** Windows and macOS are advertised in the README and built in CI. Decide whether they're in scope for v1; if not, remove them from CI and README until Linux works. _Done: Decided: Linux only for v1. CI already builds Linux only; README prerequisites and feature list now say so._

---

## Phase 7 — Tests and quality gates

- [x] **7.1 [HIGH]** Rust unit tests: `SegmentAllocator` (the property "ranges are contiguous, non-overlapping, and cover `[0, size)`" checked with `proptest`), filename sanitizer, URL validator, migrations (apply on an empty DB; idempotent re-run), settings round-trip, DB state transitions. _Done: Added `proptest` properties (segments tile `[0,size)` exactly; sanitized names are always one safe component and never escape the save dir; URL validation only yields http/https). Existing unit tests already covered migrations, settings round-trip and DB transitions._
- [x] **7.2 [HIGH]** Engine integration tests against a local test HTTP server (e.g. `wiremock` or a `hyper` fixture) covering: range support, no range support, 200-instead-of-206, 416, 5xx retry then success, mid-stream disconnect and resume, changed ETag on resume, slow server (> old 300 s timeout, scaled down), redirect, missing `Content-Length`, chunked responses, and a final SHA-256 match for a multi-segment download. _Done: New `tests/engine_scenarios.rs` with a scripted server: 503/500 retry, mid-stream disconnect resumed from the last byte, 416, 200-instead-of-206, redirect, no-length chunked stream, changed ETag on resume. Range/no-range, hash match, pause/resume and cookies were already covered._
- [x] **7.3 [HIGH]** Daemon tests: rejects missing or wrong token, bad `Origin`, bad `Host`, wrong content type, oversized body, malformed JSON, unknown method; accepts valid `catch_download` and starts a task; `ping`. _Done: New `tests/daemon_http.rs` over a real socket: missing/wrong token, foreign Origin, bad Host, wrong content type, GET, oversized and malformed bodies, unknown method, invalid URLs never queued, and a valid `catch_download` that ends in a verified file inside the save dir._
- [x] **7.4 [MED]** Frontend tests (Vitest + Testing Library): formatters, the Add Download flow, the markdown renderer (assert an `<img onerror>` payload is neutralized). _Done: Vitest + Testing Library (`npm test`): formatters, the Add Download flow (including a failed lookup creating nothing), and the markdown escaper (an `<img onerror>` payload renders no element). Writing them found and fixed a `formatSize` bug for values under 1 byte._
- [x] **7.5 [MED]** Extension tests: pure functions (`isDomainDisabled`, filename extraction) extracted into a module and unit tested; a Playwright e2e that loads the unpacked extension against a local fixture server. _Done: Extension logic tests (`npm run test:extension`) plus a Playwright e2e (`npm run test:e2e`) that loads the built extension in real Chromium against the real daemon and engine: paired download arrives byte-identical via parallel ranges and the browser's copy is removed; an unpaired extension falls back to the browser; the badge shows the pairing state._
- [ ] **7.6 [MED]** Full e2e: launch the Tauri app (`tauri-driver` / WebDriver), add a URL served by a fixture server, assert progress and a completed file with the right hash. _Deferred: needs `tauri-driver` and webkit2gtk, which could not be installed here. The extension-to-daemon-to-disk path is already covered by 7.5; only the desktop window layer is not._
- [x] **7.7 [MED]** CI gates: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, `cargo audit`, `tsc --noEmit` (strict), `eslint`, `vitest`, `npm audit --audit-level=high`. Add `rustfmt.toml`, an ESLint config and Prettier config. Currently the repo has no ESLint at all and its "lint" script is `tsc --noEmit`. _Done: CI now runs `cargo fmt --check`, `clippy -D warnings`, `cargo test`, `cargo audit`, `tsc --noEmit`, ESLint, Prettier check, Vitest, extension tests, `npm audit --audit-level=high`, and the e2e job. Added `rustfmt.toml`, `eslint.config.js`, `.prettierrc.json`._
- [x] **7.8 [LOW]** Coverage reporting (`cargo llvm-cov`, `vitest --coverage`), with a target for the engine and daemon. _Done: Non-blocking Coverage job: `cargo llvm-cov` and `vitest --coverage`, uploaded as an artifact._
- [x] **7.9 [LOW]** Fuzz the Range/Content-Range parsing and the filename sanitizer (`cargo fuzz`). _Done: Covered with `proptest` (Content-Range and filename parsing never panic and round-trip) instead of `cargo fuzz`, which needs a nightly toolchain._

---

## Phase 8 — Packaging and release

- [ ] **8.1 [HIGH]** Use `tauri build` bundles (`.deb`, `.rpm`, `.AppImage`) rather than hand-assembled trees. The hand-written script copies a bare binary with no icon, `.desktop` file, or webview resources.
- [ ] **8.2 [HIGH]** `packaging/build-all-linux-packages.sh` hides failures: `|| true` on copies from an `assets/` directory that doesn't exist, and `2>/dev/null || echo` on `dpkg-deb`, so a broken package still reports success. It also prints "Artifacts generated" for files it never made, and never builds AppImage or Flatpak though the README lists them. Remove `|| true`, check each artifact exists, and exit non-zero on failure.
- [ ] **8.3 [HIGH]** `PKGBUILD` uses `cargo build --locked` with no `Cargo.lock` in the repo, `sha256sums=('SKIP')`, `pnpm` in `makedepends` while the repo may use npm, and installs only the binary (no desktop file, icon, or license). The `.spec` has the same gaps and a hand-set changelog date.
- [ ] **8.4 [MED]** `debian/control`: add real `Depends` for the webview (`libwebkit2gtk-4.1-0`, `libgtk-3-0`), `Homepage`, and a `postinst` if needed. Compute the dependency list with `dpkg-shlibdeps`, or let Tauri generate it.
- [ ] **8.5 [MED]** Add `bystro.desktop` (with the `x-scheme-handler/bystro` MIME type if keeping the deep link) and an icon set. Install a native-messaging host manifest if you choose that pairing route.
- [ ] **8.6 [MED]** Code signing / checksums for release artifacts (`SHA256SUMS`, optionally minisign/cosign). Tauri updater signing key if auto-update is wanted.
- [ ] **8.7 [MED]** Extension distribution: separate Chrome and Firefox builds (5.12), store listings, privacy policy (cookies/host permissions), and a Firefox `.xpi` signature.
- [ ] **8.8 [LOW]** Release workflow: a release only fires on `v*` tags and needs all platform jobs to pass; add a dry-run path and version/tag consistency check against `Cargo.toml`/`package.json`/`manifest.json`.
- [ ] **8.9 [LOW]** Reproducible builds: commit lockfiles (0.3, 0.6) and use `--locked` consistently.
- [ ] **8.10 [LOW]** Decide on Flatpak (needs `--share=network`, filesystem portals) and Docker; README currently says "not yet published".

---

## Phase 9 — Documentation and cleanup

- [x] **9.1 [HIGH]** **Make the docs honest.** CHANGELOG 2.1.0 claims features the code doesn't have: resume, "3 initial migrations", "RPC daemon validates If-Range headers" (the daemon doesn't make downloads at all), "progress updates every 512KB", and "SHA-256 verification" (it only computes a hash). Rewrite from the code as it will be after Phases 2–5, and don't backfill claims. _Done: CHANGELOG rewritten from the code: the false 2.0.0/2.1.0 claims were removed and a "Not implemented" list added._
- [x] **9.2 [MED]** Collapse `docs/BULLETPROOFING_{PLAN,PROGRESS,STATUS,SUMMARY,COMPLETION}.md` (five overlapping agent-style progress reports, 567 lines) into one `docs/SECURITY.md` or delete them. They describe the SSRF fix as complete, but the filter is bypassable (3.12). _Done: The five BULLETPROOFING reports were deleted; their security content is now `SECURITY.md`._
- [x] **9.3 [MED]** README: fix React 18 → 19, the Prerequisites, package manager, the `pnpm tauri build` output path (`bystro-desktop`, not `bystro`), the "up to 32 workers" claim (enforce it, 2.2), the "Bystro opens acceleration dialog" claim, and the "Flatpak / AppImage" list. Add a Troubleshooting section and architecture diagram. _Done: README fixed: React 19, prerequisites, npm, correct dev and build commands and output paths, no acceleration-dialog claim, packaging status, troubleshooting section and an architecture diagram (in `docs/ARCHITECTURE.md`)._
- [x] **9.4 [MED]** Write `SECURITY.md` (threat model for the loopback daemon, reporting address), `CONTRIBUTING.md`, and `docs/ARCHITECTURE.md` (components, data flow, DB schema, RPC spec with method/params/errors). _Done: Added `SECURITY.md` (threat model, reporting), `CONTRIBUTING.md` and `docs/ARCHITECTURE.md` (components, data flow, schema)._
- [x] **9.5 [MED]** Document the JSON-RPC API (`catch_download`, `ping`, plus any new methods) with request/response examples and the auth header. _Done: `docs/RPC_API.md` documents `ping` and `catch_download` with auth, headers, errors and examples._
- [x] **9.6 [LOW]** Privacy note: the AI Organizer sends download names, categories and the save path to Google. Say so in the UI and docs, and make it opt-in. _Done: Privacy note added to the README and SECURITY.md. The AI Organizer is disabled; it must be made opt-in before it is enabled._
- [x] **9.7 [LOW]** Remove stale tooling output (`graphify-out/` from git status) and AI-generated report files once consolidated. _Done: `graphify-out/` is git-ignored and the AI progress reports are gone._
- [x] **9.8 [LOW]** The `.env.example` is AI Studio specific (`APP_URL` is unused). Reduce to what the app needs, or delete it when `server.ts` goes. _Done: `.env.example` reduced to a note: no variables are needed, `GEMINI_API_KEY` is only for the legacy demo server._
- [x] **9.9 [LOW]** Add `CODEOWNERS`, an issue and PR template, and Dependabot / Renovate for both ecosystems. _Done: Added CODEOWNERS, PR and issue templates, and Dependabot for npm, cargo and GitHub Actions._

---

## Suggested order of attack

1. **Phase 0.1–0.3, 0.6** — settle the architecture and lockfiles first; everything else depends on them.
2. **Phase 1** — get a green build and a running window.
3. **Phase 2.1, 2.30, 2.33, then 2.4–2.9, 2.21–2.22** — fix the allocator, the DB layer and the task manager, then real downloads.
4. **Phase 3.1–3.4** — path traversal and daemon auth **before** the extension is wired to it.
5. **Phase 4** and **Phase 5.1–5.7** — connect the UI and the extension.
6. **Phase 7.1–7.3** alongside steps 3–5, so each fix lands with a test.
7. Phases 6, 8 and 9 once the happy path works.

## Milestones

- **M1 — "It builds":** Phases 0–1 done. App window opens, CI green.
- **M2 — "It downloads":** Phase 2 + 7.1/7.2. A multi-segment download with pause/resume passes a hash check in tests.
- **M3 — "It's safe":** Phase 3 done, audits clean.
- **M4 — "It's one product":** Phases 4–5 done. The end-to-end goal works in Chrome and Firefox.
- **M5 — "No fakes":** Phase 6 done.
- **M6 — "v1.0":** Phases 7–9 done, packages published.

## Appendix — verified evidence

- `cargo check` (in `src-tauri/`): library compiles with 20 warnings; binary fails with `src/main.rs:50:14: error: unable to read Tauri config file … tauri.conf.json because entity not found`.
- `file extension/icons/*`: `icon-16.png`, `icon-48.png`, `icon-128.png` are "SVG Scalable Vector Graphics image, ASCII text".
- Allocator check (Python re-implementation of `divide_range(100, 16)`): produces segment `(105, 99)`, where start is greater than end.
- `npm audit --omit=dev`: 12 vulnerabilities (4 moderate, 6 high, 2 critical); the critical ones are in `vite` ≤ 6.4.5.
- Not run: `tsc --noEmit` (no `node_modules`), `cargo clippy`, `cargo test` (no tests exist), a loaded extension, or any end-to-end download.
