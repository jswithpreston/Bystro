# Publishing the Firefox extension

Bystro's extension ships for **Firefox only**. Publishing on addons.mozilla.org (AMO) is free;
the Chrome Web Store charges a registration fee, so there is no Chrome package. The
`extension/dist/chromium-test` build exists only so the Playwright e2e can run in Chromium and is
never released.

## Build and check

```bash
npm run build:extension          # extension/dist/firefox
npx --yes web-ext@10.10.0 lint -s extension/dist/firefox
npm run test:e2e-firefox         # real headless Firefox + the real daemon
```

The manifest needs Firefox 140 or newer (`strict_min_version`, because AMO requires
`data_collection_permissions` and Firefox only understands it from 140). The add-on id is
`bystro@jswithpreston.github.io`. Do not change it after publishing: updates are matched by id.

The release workflow attaches `bystro-extension-firefox-<version>.zip` and an identical `.xpi`
copy. These are **unsigned**: Firefox release builds refuse to install unsigned add-ons, so the
files are only for loading temporarily or for uploading to AMO.

## Try it without publishing

`about:debugging#/runtime/this-firefox` -> *Load Temporary Add-on...* -> select
`extension/dist/firefox/manifest.json`. It disappears when Firefox restarts.

## Account and signing, exactly

1. Free account: https://addons.mozilla.org/developers/ -> sign in with a Mozilla account (create
   one; enable two-factor authentication, AMO requires it to submit). No fee.
2. **Listed** = public page on addons.mozilla.org, reviewed, signed by Mozilla, auto-updates.
   **Unlisted** = signed automatically (usually within minutes) and you distribute the `.xpi`
   yourself. Both produce a file release Firefox will install.
3. API credentials for the command line: Developer Hub -> Tools -> *Manage API Keys*. You get a
   JWT issuer and a JWT secret. Keep them in your shell environment only
   (`export AMO_JWT_ISSUER=...`, `export AMO_JWT_SECRET=...`); never commit them and never paste
   them into issues or chat.
4. Check, then sign (nothing is uploaded by `lint`):

```bash
npm run build:extension
npx --yes web-ext@10.10.0 lint -s extension/dist/firefox
npx --yes web-ext@10.10.0 sign -s extension/dist/firefox --channel unlisted \
  --api-key "$AMO_JWT_ISSUER" --api-secret "$AMO_JWT_SECRET"
```

`--channel listed` submits for public review instead (you still fill the listing in the Developer
Hub). Each upload needs a higher `version` than the last one.

## Publish on AMO (listed, free)

1. Create a free account at https://addons.mozilla.org/developers/ (a Mozilla account with two-factor
   authentication is required to submit).
2. Tag a release (`vX.Y.Z`) so CI builds `bystro-extension-firefox-X.Y.Z.zip`; download it.
3. Developer Hub -> *Submit a New Add-on* -> *On this site* -> upload the zip. AMO runs the same
   linter as `web-ext lint`.
4. Fill in the listing (below). AMO reviewers read the source if it is minified; this extension is
   plain JavaScript, so no source upload is needed.
5. Submit. Review is partly automatic and can take from minutes to days. Later versions: upload a
   new zip with a higher `version` (keep `extension/manifest.json` equal to the app version, see
   `npm run version:bump`).

Command-line alternative with API keys (Developer Hub -> *Manage API Keys*):

```bash
npx --yes web-ext@10.10.0 sign --source-dir extension/dist/firefox --channel listed \
  --api-key "$AMO_JWT_ISSUER" --api-secret "$AMO_JWT_SECRET"
```

## Self-distribution (unlisted)

For people who should not use the AMO page, sign the same package as `unlisted`. Mozilla signs it
automatically and returns a `.xpi` that installs in release Firefox:

```bash
npx --yes web-ext@10.10.0 sign --source-dir extension/dist/firefox --channel unlisted \
  --api-key "$AMO_JWT_ISSUER" --api-secret "$AMO_JWT_SECRET"
```

Attach the signed `.xpi` to the GitHub release. Self-hosted add-ons only auto-update if the
manifest has an `update_url`; this one does not, so users update by installing the new `.xpi`.

## Listing text (ready to paste)

**Name:** Bystro Download Accelerator

**Summary (max 250 chars):** Send downloads, video pages, magnet links and files found on the
current page to the Bystro desktop app for fast, resumable, multi-connection downloading.

**Description:**

Bystro Download Accelerator connects Firefox to the Bystro desktop download manager running on
your own computer.

- Downloads you start in Firefox are handed to Bystro (it splits them into parallel ranges and can resume them).
- Download this page: send the page you are on (a video page, a stream, a file-sharing page) to Bystro.
- Find downloads on this page: list the files, media, magnet and FTP links on the page, tick the ones you want and send them.
- Right-click a page, link or image/video/audio and choose Download with Bystro.

Requires the free Bystro desktop app (https://github.com/jswithpreston/Bystro) to be installed and
running. Pair the extension once by pasting the key from Bystro's Browser Integration page into the
extension settings. Nothing is sent anywhere except to the Bystro app on this computer: no
analytics, no accounts, no remote code.

**Categories:** Download Management (primary). **Support site:** the repository's issues page.
**Homepage:** https://github.com/jswithpreston/Bystro. **Privacy policy:** `docs/PRIVACY.md`
(link to it on GitHub, or paste its text into the listing's privacy policy field). **License:** as
in the repository.

**Screenshots to take (1280x800 or similar):**
1. The popup connected, showing "This page" and the buttons.
2. The popup after "Find downloads" with a checklist of items.
3. The popup after sending, with "queued" next to each item.
4. The extension settings page (pairing).
5. Bystro's download list showing the received items.

**Notes to reviewer:** needs the Bystro desktop app to do anything. A reviewer can run the repo's
dev daemon instead: `cargo run --features dev-daemon --bin bystro-dev-daemon -- /tmp/bystro-data`
prints a token to paste into the settings page. Source is plain JavaScript (no build step beyond
copying files, `node extension/build.mjs`).

## Permissions to justify

| Permission | Why |
|------------|-----|
| `downloads` | Pause and cancel the browser's own copy of a download that Bystro takes over |
| `activeTab`, `scripting` | When you click "Find downloads", read the links of that one tab once. No host permissions, nothing runs in the background |
| `contextMenus` | The three right-click entries |
| `storage` | Settings and the pairing token |
| `notifications` | Tell you a download was or was not handed over |
| `alarms` | Refresh the "Bystro running" badge once a minute |
| `cookies` + optional all-sites | Only if you turn on *Send cookies to Bystro* |
| `webRequest` + optional all-sites | Only if you turn on *Detect videos and show a Download button* (off by default). Observe-only (never blocking or modifying a request): reads the response headers of media requests so the popup can list videos and the page can show a Download button. Reads headers only, never bodies; the per-tab list lives in session storage; nothing is sent anywhere except to the local Bystro app when the user clicks Download. The all-sites permission is requested when the toggle is switched on and given back when it is switched off |
| host `http://127.0.0.1:18442/*` | The local Bystro app |

## Data collection permissions declaration

The manifest has `browser_specific_settings.gecko.data_collection_permissions: { "required": ["none"] }`.
In the AMO submission form this appears as "Data collection": choose that the add-on does not
collect or transmit data (matches the manifest). If you ever add anything that leaves the machine, change
the manifest declaration, the policy and the listing together.

## What the privacy policy must say

The manifest declares `data_collection_permissions: { required: ["none"] }`: nothing is sent to
the developer or any third party. The policy must say exactly that, and be accurate about:

- The extension talks only to the Bystro app on the same computer (`127.0.0.1:18442`). It makes no
  other network requests and has no analytics or remote code.
- Download URLs, file names and referrers of intercepted downloads go to that local app and nowhere
  else.
- Cookies are opt-in. They are read only if the user enables *Send cookies to Bystro* and grants the
  optional all-sites permission, are sent only to the local app, and are held in memory only (never
  written to disk, lost when Bystro quits). Turning the option off or resetting settings revokes the
  permission.
- Video detection is opt-in. Until the user switches it on and grants the optional all-sites
  permission, the extension has no access to any page and observes no requests (the manifest's
  `webRequest` permission alone does not reach any site). When on, it reads only response headers of
  media requests, keeps the list in session storage, and sends an address to the local app only on
  a click. A content script (the Download button on videos) is registered only while both the
  setting and the permission are on; turning either off unregisters it.
- Stored by the extension: settings (in Firefox Sync storage: disabled domains, size threshold,
  toggles) and the pairing token (local storage only, never synced).
- No data is sold or shared. Contact address for questions.
