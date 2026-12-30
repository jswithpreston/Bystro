// Builds the extension. Bystro ships for Firefox ONLY (free to publish on addons.mozilla.org).
//   node extension/build.mjs
//   extension/dist/firefox        the product: zipped as bystro-extension-firefox-<v>.zip/.xpi
//   extension/dist/chromium-test  INTERNAL test harness only. Playwright cannot load Firefox
//                                 add-ons, so e2e/extension.spec.mjs runs this build in
//                                 Chromium. It is never released or published.
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const FILES = [
  "background.js",
  "lib.js",
  "pagescan.js",
  "overlay.js",
  "popup.html",
  "popup.js",
  "options.html",
  "options.js",
  "confirm.html",
  "confirm.js",
];
const FIREFOX_ID = "bystro@jswithpreston.github.io";

export function chromiumTestManifest(base) {
  return structuredClone(base);
}

export function firefoxManifest(base) {
  const m = structuredClone(base);
  delete m.minimum_chrome_version;
  // Firefox runs MV3 background code as an event page made of scripts, not a service worker.
  m.background = { scripts: ["lib.js", "pagescan.js", "background.js"] };
  m.browser_specific_settings = {
    gecko: {
      id: FIREFOX_ID,
      strict_min_version: "140.0",
      // 140 is the first Firefox that understands data_collection_permissions (AMO needs it).
      // Cookies and URLs go only to the Bystro app on this computer.
      data_collection_permissions: { required: ["none"] },
    },
    // The downloads API is not available on Android, so this only silences the AMO linter
    // about data_collection_permissions needing Android 142+.
    gecko_android: { strict_min_version: "142.0" },
  };
  return m;
}

function emit(name, manifest, outRoot) {
  const out = join(outRoot, name);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(join(out, "icons"), { recursive: true });
  for (const f of FILES) cpSync(join(here, f), join(out, f));
  for (const s of [16, 48, 128])
    cpSync(join(here, `icons/icon-${s}.png`), join(out, `icons/icon-${s}.png`));
  writeFileSync(join(out, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
  return out;
}

export function build(outRoot = join(here, "dist")) {
  const base = JSON.parse(readFileSync(join(here, "manifest.json"), "utf8"));
  // [firefox (shipped), chromium-test (internal e2e only)]
  return [
    emit("firefox", firefoxManifest(base), outRoot),
    emit("chromium-test", chromiumTestManifest(base), outRoot),
  ];
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  for (const dir of build()) console.log("built", dir);
}
