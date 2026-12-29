import { spawnSync } from "node:child_process";
import assert from "node:assert/strict";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { checkVersions, readVersions, writeVersion } from "../version-lib.mjs";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const FILES = [
  "package.json",
  "package-lock.json",
  "src-tauri/Cargo.toml",
  "src-tauri/Cargo.lock",
  "src-tauri/tauri.conf.json",
  "extension/manifest.json",
];

function sandbox() {
  const dir = mkdtempSync(join(tmpdir(), "bystro-ver-"));
  for (const f of FILES) {
    mkdirSync(dirname(join(dir, f)), { recursive: true });
    cpSync(join(repo, f), join(dir, f));
  }
  return dir;
}

test("real repo versions agree", () => {
  assert.deepEqual(checkVersions(repo), []);
});

test("bump updates all four files and both lockfiles", () => {
  const dir = sandbox();
  writeVersion(dir, "9.8.7");
  for (const v of Object.values(readVersions(dir))) assert.equal(v, "9.8.7");
  assert.equal(
    JSON.parse(readFileSync(join(dir, "package-lock.json"), "utf8")).packages[""].version,
    "9.8.7"
  );
  assert.match(
    readFileSync(join(dir, "src-tauri/Cargo.lock"), "utf8"),
    /name = "bystro-desktop"\nversion = "9.8.7"/
  );
  assert.deepEqual(checkVersions(dir, "v9.8.7"), []);
  assert.deepEqual(checkVersions(dir, "refs/tags/v9.8.7"), []);
});

test("bump touches only the app's own version in Cargo.toml", () => {
  const dir = sandbox();
  const before = readFileSync(join(dir, "src-tauri/Cargo.toml"), "utf8");
  writeVersion(dir, "3.0.0");
  const after = readFileSync(join(dir, "src-tauri/Cargo.toml"), "utf8");
  const changed = after.split("\n").filter((l, i) => l !== before.split("\n")[i]);
  assert.deepEqual(changed, ['version = "3.0.0"']);
});

test("check reports a disagreeing file and a wrong tag", () => {
  const dir = sandbox();
  const p = join(dir, "extension/manifest.json");
  const m = JSON.parse(readFileSync(p, "utf8"));
  m.version = "0.0.1";
  writeFileSync(p, JSON.stringify(m));
  assert.match(checkVersions(dir)[0], /disagree/);
  writeVersion(dir, "1.2.3");
  assert.match(checkVersions(dir, "v1.2.4")[0], /tag is v1.2.4/);
});

test("bump rejects a non-version", () => {
  const dir = sandbox();
  assert.throws(() => writeVersion(dir, "v1.2"), /not a version/);
  assert.throws(() => writeVersion(dir, "1.2.3; rm"), /not a version/);
});

test("check-version CLI exits non-zero on mismatch", () => {
  const ok = spawnSync("node", [join(repo, "scripts/check-version.mjs")]);
  assert.equal(ok.status, 0);
  const bad = spawnSync("node", [join(repo, "scripts/check-version.mjs"), "v99.0.0"]);
  assert.equal(bad.status, 1);
  assert.match(bad.stderr.toString(), /tag is v99.0.0/);
});
