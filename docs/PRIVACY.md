# Privacy policy: Bystro Download Accelerator (Firefox extension)

_Last updated: 2026-12-29._

The extension is a bridge between Firefox and the Bystro desktop app on **your own computer**.
It does not collect, transmit, sell or share personal data with the developer or anyone else.
The add-on manifest declares `data_collection_permissions: required: none`.

## What the extension reads, and when

| Data | When it is read | Where it goes |
|------|-----------------|---------------|
| Address (URL), file name and referring page of a browser download | When Firefox starts a download and automatic interception is on | Only to the Bystro app at `http://127.0.0.1:18442` on this computer |
| Address of the current page | Only when you click **Download this page** or the *Download page with Bystro* menu entry | Only to the local Bystro app |
| Links, media sources, magnet links on the current page | Only when you click **Find downloads on this page**. The scan runs once, in that tab, using the `activeTab` permission granted by that click. The extension has no permission to read pages in the background. Items are shown in the popup; only the ones you select are sent | Only the selected items go to the local Bystro app |
| Link or media address you right-click | Only when you choose *Download link/media with Bystro* | Only to the local Bystro app |
| Addresses and types of videos, audio files and streaming playlists that a page loads | Only if you turn on **Detect videos and show a Download button** and grant the optional all-sites permission. Off by default. The extension reads response headers (the content type and length), never page content or response bodies. A short list per tab is kept in memory/session storage and is gone when the browser closes or the tab navigates | Nothing leaves the browser until you click **Download** on an item or on a video's button; then only that address (and the page address) goes to the local Bystro app |
| Cookies for a download's site | Only if you turn on **Send cookies to Bystro** and grant the optional all-sites permission. Off by default | Only to the local Bystro app, held in memory there, never written to disk |

## What the extension stores

- Settings (disabled sites, minimum size, toggles): in Firefox's own extension storage, which
  Firefox may sync across your own devices if you use Firefox Sync.
- The pairing token: in local extension storage on this computer only. It is never synced and
  never sent anywhere except as the `Authorization` header to the local Bystro app.

## What it does not do

- No analytics, telemetry, advertising, tracking or crash reporting.
- No network requests of its own except to `127.0.0.1:18442`.
- No remote code: all code ships inside the package.
- Pages cannot read or control the extension. Everything found on a page is treated as untrusted
  and only `http`, `https`, `ftp`, `ftps` and `magnet` addresses are ever sent.

After the local Bystro app receives a link it downloads it from the original website, like any
download manager. That traffic is the app's, not the extension's, and is covered by the Bystro
app's own documentation.

## Contact

Questions: open an issue at https://github.com/jswithpreston/Bystro/issues
