# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [2.1.0] - 2026-07-29

### Added
- **Resume Support**: Downloads can now be paused and resumed using HTTP Range headers with ETag/Last-Modified validation
- **Checksum Verification**: Automatic SHA-256 verification on download completion
- **Retry with Exponential Backoff**: Network errors trigger automatic retries (3 attempts with 500ms, 1s, 2s delays)
- **SQLite WAL Mode**: Enabled Write-Ahead Logging for better concurrent access
- **Database Migrations**: Schema versioning with migration system (3 initial migrations)
- **GitHub Actions CI**: Full CI pipeline with lint, test, and multi-platform builds (Linux, Windows, macOS)
- **Browser Extension (Manifest V3)**: Complete extension with background worker, popup, and options page
- **Linux Package Builds**: Automated `.deb`, `.rpm`, `AppImage`, and `tar.gz` creation in CI

### Fixed
- **Critical**: TCP workers now actually write downloaded bytes to disk (was streaming to memory only)
- **Critical**: Segment allocator off-by-one errors in range division fixed with `div_ceil`
- **High**: `set_len()` made non-fatal for filesystem compatibility
- **High**: CORS restricted from `*` to `chrome-extension://*` origins
- **High**: SQL injection prevented in `execute_raw_query` (now only allows SELECT/WITH)

### Changed
- Download engine fetches headers (HEAD request) before starting for ETag/Last-Modified capture
- TCP workers use If-Range header for safe resume validation
- Progress updates every 512KB instead of 512KB per segment
- Output file moved from temp to final location only after checksum verification
- Database connection now uses `Arc<Mutex<Connection>>` for thread safety
- Added `sha2`, `md5`, `hex` dependencies for checksum support
- Updated `reqwest` with `cookies`, `gzip`, `brotli` features

### Security
- RPC daemon now validates If-Range headers to prevent corrupted resumes
- Raw SQL queries restricted to read-only operations
- Extension requests cookies only for intercepted download URLs

## [2.0.0] - 2026-07-28

### Added
- Initial release of Bystro v2.0
- Rust/Tokio async backend with Tauri 2.0 desktop frontend
- Parallel HTTP range downloads (up to 32 workers)
- Embedded SQLite for crash-resilient state persistence
- Local JSON-RPC daemon (port 18442) for browser extension interception
- React/TypeScript UI with real-time segment visualization
- AI-powered file categorization (Apps, ISOs, Media, Docs, Archives)
- Cross-platform Linux packaging (deb, rpm, AppImage, Flatpak, tar.gz)

### Changed
- Complete rewrite from v1.x (Python/GTK) to Rust/Tauri architecture

## [1.x] - Legacy

Previous Python/GTK implementation. No longer maintained.

---

## Release Checklist

For each release:

- [ ] Update version in `package.json`, `src-tauri/Cargo.toml`, `extension/manifest.json`
- [ ] Update `CHANGELOG.md` with release notes
- [ ] Create git tag: `git tag -a vX.Y.Z -m "Release vX.Y.Z"`
- [ ] Push tag: `git push origin vX.Y.Z`
- [ ] GitHub Actions builds and creates release automatically
- [ ] Verify Linux packages in `build-out/`
- [ ] Manually publish browser extension to Chrome Web Store / Firefox Add-ons
- [ ] Update AUR/Homebrew/Scoop/Nix/Flatpak packages (community maintained)