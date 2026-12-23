# Contributing

## Setup

- Rust (stable) and Node.js 22 with npm
- Linux build libraries for Tauri: `libwebkit2gtk-4.1-dev libgtk-3-dev libssl-dev pkg-config`
  (package names differ on other distros)

```bash
npm install
npm run tauri dev        # desktop app with hot reload
```

## Checks (the same ones CI runs)

```bash
cd src-tauri && cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
npm run lint && npm run format:check && npm test
npm run test:extension
npm run build:extension && npm run test:e2e   # needs Chromium: npx playwright install chromium
```

Format with `cargo fmt --all` and `npm run format`.

## Pull requests

- One topic per PR, with a test for behaviour changes. Engine and daemon changes should add a
  scenario to `src-tauri/tests/`.
- Commit messages follow Conventional Commits (`feat:`, `fix:`, `test:`, `docs:`).
- Update `CHANGELOG.md` under Unreleased and keep docs in step with the code. Do not describe
  features that are not implemented.
- Security issues: see [SECURITY.md](SECURITY.md), do not file them as public issues.
