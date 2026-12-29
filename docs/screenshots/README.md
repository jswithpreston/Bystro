# Screenshots for the store listing

The AppStream file (`packaging/flatpak/io.github.jswithpreston.Bystro.metainfo.xml`) points at these
files on `raw.githubusercontent.com` at a release tag. They were captured on 2026-12-30 (the owner's real window, no personal paths) and padded to 16:9 with
the app's own background colour. Both show empty states; replace them with fuller shots (a few
downloads, a pasted link with its lookup shown) whenever convenient. Flathub rejects a listing whose
screenshot URLs do not resolve, so the URLs only work once the release tag exists.

Required files (PNG, 16:9 or similar, at least 1248x702 is typical, no window shadows needed):

| File | Content |
| --- | --- |
| `main-window.png` | The main window with a few downloads in progress and finished |
| `add-download.png` | The Add Download dialog after a lookup (name and size shown) |

How: run `npm run tauri dev` (or the installed app), put the window at about 1280x720, take the
screenshot with Spectacle (KDE, `Meta+Shift+PrintScreen` for a window) and save as PNG here. Use only
harmless files (for example a public test file); no personal paths, tokens or browsing history.
Commit the files, tag the release, then make sure the URLs in the metainfo (`v2.0.0` in the path)
resolve. There is no automated capture script: the real window needs the Tauri runtime, and the
existing Playwright setup only drives the browser extension and a headless daemon.
