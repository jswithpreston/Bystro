# Testing the Firefox extension by hand

Automated tests (`npm run test:extension`, `npm run test:e2e-firefox`) cover the extension against a
local fixture server. These steps cover what only a real desktop can: real sites. Allow 20 minutes.

## 0. Prepare

1. Start the Bystro app (or `cargo run --features dev-daemon --bin bystro-dev-daemon -- /tmp/bystro-data`).
2. `npm run build:extension`.
3. Firefox -> address bar `about:debugging#/runtime/this-firefox` -> *Load Temporary Add-on...* ->
   choose `extension/dist/firefox/manifest.json`. (Firefox 140 or newer. It disappears on restart.)
4. Pin the Bystro icon to the toolbar (puzzle icon -> pin).

**Expected:** a Bystro icon appears. A grey `off` badge means Bystro is not running; `!` means not paired.

## 1. Pair

1. In the Bystro app open *Browser Integration* and copy the key.
2. Click the toolbar icon -> *Settings* -> paste the key -> *Connect*.

**Expected:** "Paired". The popup shows "Connected to Bystro" and the badge clears.

## 2. Intercepted download

Open a page with a big file (for example a Linux ISO or any .zip over 1 MB) and click it.

**Expected:** a notification "Bystro download started"; the file appears in Bystro and downloads
in parallel; Firefox's own download list stays empty.

## 3. Download this page (video sites)

1. Open a TikTok video page (`https://www.tiktok.com/@user/video/...`) and click the toolbar icon.
2. Click **Download this page**.
3. Repeat on a YouTube watch page.

**Expected:** "Page sent to Bystro."; a new row appears in Bystro and, after it resolves the media
with yt-dlp, downloads the video. This needs yt-dlp installed. If a site changes and the row fails,
note the error text shown in Bystro. The same works from right-click -> *Download page with Bystro*.
(Not covered by any automated test: real TikTok/YouTube.)

## 4. Find downloads on this page

1. Open a page with several links to files, for example a software download index or a directory
   listing, then click the icon -> **Find downloads on this page**.
2. Tick a few items (or *Select all*) and click **Send N to Bystro**.

**Expected:** a checklist with name, host and a type badge (file, video, audio, magnet, torrent,
ftp, sharing, stream). Each sent item shows "queued" (or "failed: reason"). Bystro shows the rows.
If the page has `blob:` videos the popup says how many were skipped and why.

## 5. Magnet and link menu

1. On a page with a `magnet:` link, right-click it -> *Download link with Bystro*.
2. Right-click a video or image -> *Download media with Bystro*.

**Expected:** "Link sent to Bystro" / "Media sent to Bystro"; the magnet shows as a torrent row.

## 6. Not running and not paired

1. Quit Bystro, click the icon.
   **Expected:** "Bystro is not running"; **Download this page** is disabled with that reason;
   clicking a normal download link downloads in Firefox as usual.
2. Start Bystro, in the extension settings paste a wrong key.
   **Expected:** "Bystro is running but this extension is not paired"; the page button is disabled with
   that reason; browser downloads still work in Firefox.

## 7. Bystro is started automatically

1. Quit Bystro completely (tray icon included), then click a download link in Zen/Firefox.
   **Expected:** Firefox asks once whether to open Bystro for `bystro://` links; tick "always allow".
   Bystro starts minimized, and the download is taken over (confirm popup, then it runs in Bystro).
   Repeat: no prompt, same result. A blank tab may flash and closes itself within seconds.
2. Turn off "Start Bystro automatically" in settings, quit Bystro, click a download.
   **Expected:** nothing is launched; the browser downloads the file itself.

## Report

If a step does not match, note the step number, the site and the text shown, and open an issue at
https://github.com/jswithpreston/Bystro/issues.

## Video detection (opt-in)

1. Extension settings -> **Video detection** -> switch on. Firefox asks for access to all sites:
   allow it.
2. Open a page with a plain video (any site that plays an `.mp4`), play it, and hover it: a green
   **Download with Bystro** button appears at the top right. Click it: the video appears in Bystro.
3. Open the toolbar popup on that page: **Videos and files detected on this page** lists what the
   page loaded; **Download** sends one.
4. On YouTube or TikTok the button sends the page address (yt-dlp does the work).
5. Switch the setting off: the button disappears and the all-sites permission is given back.


## Confirm popup when Bystro takes over a download

1. In Zen/Firefox, with Bystro running and the extension paired, click a download link (setting *When Bystro takes over a download*: **Ask in a browser popup**, the default).
2. **Expected:** a small Bystro window appears in front of the browser showing the file name, host, size, a live progress bar and speed. The download is already running. No extension notification appears.
3. **Cancel** (or Escape) stops it and deletes the file and everything written; the Bystro list no longer shows it. **Start download** keeps it and closes the window. Closing the window with the X also keeps the download.
4. Choose **Ask in the Bystro window**: the dialog appears inside Bystro instead and no browser popup opens.
5. Choose **Do not ask**: downloads start in Bystro without a dialog and the "Bystro download started" notification shows.
