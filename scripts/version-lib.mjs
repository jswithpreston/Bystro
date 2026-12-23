// Shared helpers for reading and writing the one app version that lives in four files.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export const SEMVER = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;

// [label, relative path, how to read, how to write]
const CARGO_RE = /(\[package\][^[]*?\nversion\s*=\s*")([^"]+)(")/;
const LOCK_RE = /(\[\[package\]\]\nname = "bystro-desktop"\nversion = ")([^"]+)(")/;

const json = (file) => ({
  read: (root) => JSON.parse(readFileSync(join(root, file), "utf8")).version,
  write: (root, v) => {
    const path = join(root, file);
    const raw = readFileSync(path, "utf8");
    const data = JSON.parse(raw);
    data.version = v;
    writeFileSync(path, JSON.stringify(data, null, 2) + (raw.endsWith("\n") ? "\n" : ""));
  },
});

export const SOURCES = [
  { name: "package.json", file: "package.json", ...json("package.json") },
  {
    name: "src-tauri/tauri.conf.json",
    file: "src-tauri/tauri.conf.json",
    ...json("src-tauri/tauri.conf.json"),
  },
  {
    name: "extension/manifest.json",
    file: "extension/manifest.json",
    ...json("extension/manifest.json"),
  },
  {
    name: "src-tauri/Cargo.toml",
    file: "src-tauri/Cargo.toml",
    read: (root) => {
      const m = readFileSync(join(root, "src-tauri/Cargo.toml"), "utf8").match(CARGO_RE);
      if (!m) throw new Error("no [package] version in src-tauri/Cargo.toml");
      return m[2];
    },
    write: (root, v) => {
      const path = join(root, "src-tauri/Cargo.toml");
      const raw = readFileSync(path, "utf8");
      if (!CARGO_RE.test(raw)) throw new Error("no [package] version in src-tauri/Cargo.toml");
      writeFileSync(path, raw.replace(CARGO_RE, `$1${v}$3`));
    },
  },
];

export function readVersions(root) {
  return Object.fromEntries(SOURCES.map((s) => [s.name, s.read(root)]));
}

// Lockfiles also record the app version; keep them in step so `npm ci` and `cargo --locked` pass.
export function writeVersion(root, v) {
  if (!SEMVER.test(v)) throw new Error(`"${v}" is not a version like 1.2.3`);
  for (const s of SOURCES) s.write(root, v);
  const npmLock = join(root, "package-lock.json");
  const lock = JSON.parse(readFileSync(npmLock, "utf8"));
  lock.version = v;
  if (lock.packages?.[""]) lock.packages[""].version = v;
  writeFileSync(npmLock, JSON.stringify(lock, null, 2) + "\n");
  const cargoLock = join(root, "src-tauri/Cargo.lock");
  const raw = readFileSync(cargoLock, "utf8");
  if (!LOCK_RE.test(raw)) throw new Error("bystro-desktop not found in src-tauri/Cargo.lock");
  writeFileSync(cargoLock, raw.replace(LOCK_RE, `$1${v}$3`));
}

// Returns a list of problems; empty means all four files agree (and match `tag` if given).
export function checkVersions(root, tag) {
  const versions = readVersions(root);
  const problems = [];
  const distinct = new Set(Object.values(versions));
  if (distinct.size > 1) {
    problems.push(
      "versions disagree: " +
        Object.entries(versions)
          .map(([k, v]) => `${k}=${v}`)
          .join(", ")
    );
  }
  if (tag !== undefined) {
    const want = tag.replace(/^refs\/tags\//, "").replace(/^v/, "");
    for (const [k, v] of Object.entries(versions)) {
      if (v !== want) problems.push(`${k} is ${v} but the tag is ${tag}`);
    }
  }
  return problems;
}
