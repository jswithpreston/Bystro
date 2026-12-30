# Flatpak packaging

App id: `io.github.jswithpreston.Bystro` (must be identical in the manifest, the desktop file, the
metainfo and the icon file names). Runtime: GNOME 51 (ships `webkit2gtk-4.1`, which Tauri 2 needs).

| File | Purpose |
| --- | --- |
| `io.github.jswithpreston.Bystro.yml` | The manifest |
| `io.github.jswithpreston.Bystro.desktop` | Desktop entry (`Exec=bystro-desktop`, magnet and torrent handler) |
| `io.github.jswithpreston.Bystro.metainfo.xml` | AppStream data |
| `io.github.jswithpreston.Bystro.svg` / `.png` | Icons (copied from `bystro-logo/`) |
| `cargo-sources.json` | Offline crate sources, generated from `src-tauri/Cargo.lock` |
| `node-sources.json` | Offline npm sources, generated from `package-lock.json` |

## Build and test locally

```sh
sudo dnf install flatpak-builder
flatpak install flathub org.gnome.Platform//51 org.gnome.Sdk//51 \
  org.freedesktop.Sdk.Extension.rust-stable//26.08 org.freedesktop.Sdk.Extension.node22//26.08
flatpak-builder --user --install --force-clean build packaging/flatpak/io.github.jswithpreston.Bystro.yml
flatpak run io.github.jswithpreston.Bystro
```

To build your uncommitted working tree instead of the pinned tag, temporarily replace the `git`
source of the `bystro` module with `- type: dir` / `path: ../..` (do not submit that to Flathub).

## Regenerate the source lists (after any change to Cargo.lock or package-lock.json)

```sh
python3 -m venv /tmp/fbt && /tmp/fbt/bin/pip install aiohttp tomlkit \
  "git+https://github.com/flatpak/flatpak-builder-tools@9d86d336a39b9af38b86f114b6ce5820fe260f91#subdirectory=node"
curl -LO https://raw.githubusercontent.com/flatpak/flatpak-builder-tools/9d86d336a39b9af38b86f114b6ce5820fe260f91/cargo/flatpak-cargo-generator.py
/tmp/fbt/bin/python flatpak-cargo-generator.py src-tauri/Cargo.lock -o packaging/flatpak/cargo-sources.json
/tmp/fbt/bin/flatpak-node-generator --no-playwright-browsers npm package-lock.json -o packaging/flatpak/node-sources.json
```

Both files were generated this way on 2026-12-29 and are consistent with the lockfiles at that
time. The manifest was built locally with flatpak-builder 1.4.12 (using a temporary copy that
replaces the git source with `type: dir`) and the app started; the git source itself, screenshots
and a real download in the sandbox were not tested. Always pass `--no-playwright-browsers` to the node
generator: without it the file lists about 500 MB of Playwright test browsers the build never uses,
and a slow connection then fails the build with "Operation too slow". The committed
`node-sources.json` has those ten entries removed.

## Pin the source

The `bystro` module uses the `v2.0.0` tag plus a `commit:` line. The commit is a placeholder of
zeros. After tagging a release run `git rev-parse v2.0.0^{commit}` and paste the result. The files
in `packaging/flatpak/` that the manifest installs come from that commit, so commit and push them
before tagging. Screenshots (see `docs/screenshots/README.md`) must exist at that tag too.

## Helper tools inside the sandbox

The sandbox cannot see host tools, so the manifest builds `yt-dlp` (upstream zipapp, sha256 pinned;
needs the runtime's python3), `ffmpeg` 9.1 (minimal source build, no GPL parts) and `megatools`
1.12.3 into `/app/bin`. The app finds them through `BYSTRO_YTDLP` and `BYSTRO_MEGATOOLS`, set with
`--env=` in `finish-args`, and `/app/bin` is on `PATH` for ffmpeg. No Rust change was needed
(`resolver.rs` and `delegated.rs` already honour those variables). yt-dlp's pin is not
auto-updated; sites break when it gets old, so bump it regularly.

## Why these permissions

- `--share=network`: all downloads, FTP, torrents. The extension handoff listens on
  `127.0.0.1:18442`. With `--share=network` the sandbox shares the host network namespace, so that
  loopback port is the host's: a host Firefox reaches it. This follows from Flatpak's documented
  meaning of `--share=network` (no separate network namespace); it was NOT tested end to end. A
  Flatpak Firefox also shares the host network if it has `--share=network` (it does), so it works
  too. Without `--share=network` the app would have its own empty loopback.
- `--socket=wayland`, `--socket=fallback-x11`, `--share=ipc`, `--device=dri`: window and WebKitGTK
  rendering.
- `--filesystem=xdg-download`: the default save folder. Other folders chosen in the file dialog go
  through the portal. The app has no tray icon and no notification plugin, so no D-Bus talk names
  were added.

## Notes from the first build

- The first build compiles ffmpeg 9.1 and all crates; expect it to take a long while.
- `TAURI_CONFIG` is meant to make the Wayland app id equal the Flatpak id; whether the window
  really gets that id was not checked.
- Build state lives in `.flatpak-builder/` by default; delete it afterwards, it is large.
