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
`bystro@prestron.org`. Do not change it after publishing: updates are matched by id.

The release workflow attaches `bystro-extension-firefox-<version>.zip` and an identical `.xpi`
copy. These are **unsigned**: Firefox release builds refuse to install unsigned add-ons, so the
files are only for loading temporarily or for uploading to AMO.

## Try it without publishing

`about:debugging#/runtime/this-firefox` -> *Load Temporary Add-on...* -> select
`extension/dist/firefox/manifest.json`. It disappears when Firefox restarts.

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

## Listing fields to prepare

- Name: Bystro Download Accelerator. Summary (max 250 chars): hands browser downloads to the Bystro
  desktop app for parallel, resumable downloading.
- Description: what it does, that it needs the Bystro desktop app running on the same computer, and
  the one-time pairing step.
- Categories: Download Management. Support site / email, homepage (the GitHub repo), license.
- Icon (128 px, included) and 1 to 3 screenshots (popup, options page, a download in Bystro).
- Privacy policy URL (a hosted page, for example the repository's `PRIVACY.md` rendered on GitHub).
- Notes to reviewer: needs the Bystro app to do anything; the dev daemon in the repo
  (`cargo run --features dev-daemon --bin bystro-dev-daemon`) lets a reviewer test it.

Permissions to justify in the notes: `downloads` (pause and cancel the browser's copy),
`cookies` plus the optional all-sites permission (only if the user turns on *Send cookies*),
`storage`, `contextMenus`, `notifications`, `alarms` (status badge), and the host permission for
`http://127.0.0.1:18442` (the local Bystro daemon).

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
- Stored by the extension: settings (in Firefox Sync storage: disabled domains, size threshold,
  toggles) and the pairing token (local storage only, never synced).
- No data is sold or shared. Contact address for questions.
