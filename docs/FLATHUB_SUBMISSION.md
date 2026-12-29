# Flathub submission checklist

No pull request has been opened. The owner (GitHub account `jswithpreston`) does this, or
explicitly authorises someone to. The manifest built and started locally once (see packaging/flatpak/README.md); redo steps 1 and 2
with the real git source before anything else. Source of the process: <https://docs.flathub.org/docs/for-app-authors/submission>
and the Requirements and MetaInfo pages next to it; re-read them, they change.

## 0. Prerequisites

- App id `io.github.jswithpreston.Bystro`: Flathub accepts `io.github.<user>.<App>` for a GitHub
  account the submitter controls. Verification of the id (the "verified" badge) is done afterwards
  in the Flathub developer portal (log in with GitHub; for `io.github.*` ids it checks you own the
  account/repo, no file needs hosting for GitHub-hosted ids).
- Read Flathub's Generative AI policy; this packaging was prepared with AI assistance and the
  submitter must review and understand everything they submit.
- A public release tag with the files in `packaging/flatpak/` committed, and real screenshots
  (`docs/screenshots/README.md`). The metainfo's release date and version must match the tag.
- Install tools: `sudo dnf install flatpak-builder` and
  `flatpak install flathub org.flatpak.Builder`.

## 1. Build and run locally

```sh
flatpak-builder --user --install --force-clean build packaging/flatpak/io.github.jswithpreston.Bystro.yml
flatpak run io.github.jswithpreston.Bystro
```

Test: window opens; add an HTTP download into Downloads; open a `magnet:` link; pair the Firefox
extension (host Firefox -> `127.0.0.1:18442`); a yt-dlp page, an HLS link and a Mega link
(`flatpak run --command=sh io.github.jswithpreston.Bystro -c 'yt-dlp --version; ffmpeg -version | head -1; megatools --version'`).
Fix `commit:` first (`git rev-parse v2.0.0^{commit}`) or the git source will fail.

## 2. Lint (also what Flathub's bot runs)

```sh
flatpak run --command=flatpak-builder-lint org.flatpak.Builder manifest packaging/flatpak/io.github.jswithpreston.Bystro.yml
flatpak run --command=flatpak-builder-lint org.flatpak.Builder repo repo   # after building with --repo=repo
appstreamcli validate --pedantic --explain packaging/flatpak/io.github.jswithpreston.Bystro.metainfo.xml
desktop-file-validate packaging/flatpak/io.github.jswithpreston.Bystro.desktop
```

Last run: manifest lint clean apart from the placeholder `commit`; the built tree only flagged missing screenshots. Known: `appstreamcli --pedantic` notes `cid-contains-uppercase-letter` for this id. It is a pedantic
hint only; the id is fixed. Expect Flathub to ask about `--share=network` (needed), `--device=dri`
and `--filesystem=xdg-download`; the explanations are in packaging/flatpak/README.md. Flathub
reviews permissions in the PR, so paste those reasons there.

## 3. Open the submission PR (owner only)

1. Fork `flathub/flathub` with "Copy the master branch only" UNchecked
   (or `gh repo fork --clone flathub/flathub && cd flathub && git checkout --track origin/new-pr`).
2. `git checkout -b add-bystro new-pr`.
3. Copy into the fork root: the manifest as `io.github.jswithpreston.Bystro.yml`, `cargo-sources.json`
   and `node-sources.json`. The desktop file, metainfo and icons are installed from the source
   commit, so they need not be copied (only files the manifest references by relative path).
4. Commit, push, and open the PR against base branch `new-pr` (NOT `master`), titled
   `Add io.github.jswithpreston.Bystro`. Fill in the PR template checklist honestly.
5. A bot builds the manifest and posts results; reviewers (volunteers) comment. Answer in the same
   PR, never close and reopen it. Comment `bot, build` to rerun the test build if needed.
6. After merge Flathub creates `flathub/io.github.jswithpreston.Bystro`; you get an invitation to
   maintain it. Later updates are PRs/commits there (a flatpak-external-data-checker bot can bump
   sources if you add `x-checker-data`), not new submissions.

## 4. After it is live

- Verify the app id in <https://flathub.org/developers>.
- Bump yt-dlp in the manifest regularly; the pinned release goes stale and sites break.
- COSMIC Store (System76 COSMIC desktop) is a Flatpak-based store; its source repository ships
  Flathub statistics tooling and it lists Flathub apps, so once Bystro is on Flathub it should appear
  there with no separate submission. This was not confirmed against official COSMIC documentation
  (the store's README is only "WIP COSMIC Store"); check after publication by searching the store
  on a COSMIC install. Its search quality depends on the AppStream data, so keep the
  metainfo complete.
