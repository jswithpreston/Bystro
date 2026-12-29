// Sets the one app version everywhere (the four manifests plus both lockfiles).
//   node scripts/bump-version.mjs 2.1.0
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { writeVersion } from "./version-lib.mjs";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const v = process.argv[2];
if (!v) {
  console.error("usage: node scripts/bump-version.mjs <x.y.z>");
  process.exit(2);
}
try {
  writeVersion(root, v);
} catch (e) {
  console.error("error: " + e.message);
  process.exit(1);
}
console.log(`bumped to ${v}. Review with git diff, then commit and tag v${v}.`);
