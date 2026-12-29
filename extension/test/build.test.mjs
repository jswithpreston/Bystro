import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, existsSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { build } from "../build.mjs";

test("builds the Firefox product plus an internal Chromium test build", () => {
  const root = mkdtempSync(join(tmpdir(), "bystro-ext-"));
  const [firefox, chrome] = build(root);
  const cm = JSON.parse(readFileSync(join(chrome, "manifest.json"), "utf8"));
  const fm = JSON.parse(readFileSync(join(firefox, "manifest.json"), "utf8"));

  assert.equal(cm.background.service_worker, "background.js");
  assert.equal(cm.browser_specific_settings, undefined);

  assert.equal(fm.background.service_worker, undefined);
  assert.deepEqual(fm.background.scripts, ["lib.js", "pagescan.js", "background.js"]);
  assert.ok(fm.browser_specific_settings.gecko.id);
  assert.equal(fm.browser_specific_settings.gecko.strict_min_version, "140.0");
  assert.deepEqual(fm.browser_specific_settings.gecko.data_collection_permissions, {
    required: ["none"],
  });
  assert.match(chrome, /chromium-test$/);
  assert.equal(fm.minimum_chrome_version, undefined);

  for (const m of [cm, fm]) {
    assert.ok(m.permissions.includes("notifications"), "background.js uses chrome.notifications");
    assert.ok(!m.host_permissions.includes("<all_urls>"), "broad access must stay optional");
    // every file the manifest or pages reference must ship
    for (const dir of [firefox, chrome]) {
      for (const f of [
        "background.js",
        "lib.js",
        "pagescan.js",
        "popup.html",
        "popup.js",
        "options.html",
        "options.js",
        ...Object.values(m.icons),
      ]) {
        assert.ok(existsSync(join(dir, f)), `${f} missing from ${dir}`);
      }
    }
  }
});
