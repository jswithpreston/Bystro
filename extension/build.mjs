// Builds one loadable folder per browser: extension/dist/chrome and extension/dist/firefox.
//   node extension/build.mjs
// The two browsers need different manifests (service_worker vs. background scripts, and
// Firefox needs an add-on id), so the same folder cannot be zipped for both.
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const FILES = ["background.js", "lib.js", "popup.html", "popup.js", "options.html", "options.js"];
const FIREFOX_ID = "bystro@prestron.org";

export function chromeManifest(base) {
  return structuredClone(base);
}

export function firefoxManifest(base) {
  const m = structuredClone(base);
  delete m.minimum_chrome_version;
  // Firefox runs MV3 background code as an event page made of scripts, not a service worker.
  m.background = { scripts: ["lib.js", "background.js"] };
  m.browser_specific_settings = {
    gecko: {
      id: FIREFOX_ID,
      strict_min_version: "128.0",
      // Cookies and URLs go only to the Bystro app on this computer.
      data_collection_permissions: { required: ["none"] },
    },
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
  return [
    emit("chrome", chromeManifest(base), outRoot),
    emit("firefox", firefoxManifest(base), outRoot),
  ];
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  for (const dir of build()) console.log("built", dir);
}
