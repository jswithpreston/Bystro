// Fails unless package.json, Cargo.toml, tauri.conf.json and extension/manifest.json all
// carry the same version. With a tag argument (v2.1.0 or refs/tags/v2.1.0) they must equal it.
//   node scripts/check-version.mjs [tag]
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { checkVersions, readVersions } from "./version-lib.mjs";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const tag = process.argv[2];
const problems = checkVersions(root, tag);
if (problems.length) {
  for (const p of problems) console.error("error: " + p);
  process.exit(1);
}
console.log("version ok:", Object.values(readVersions(root))[0], tag ? `(matches ${tag})` : "");
