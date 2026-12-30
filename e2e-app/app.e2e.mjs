// Full-app end-to-end test: launches the real built Tauri app through tauri-driver and
// WebKitWebDriver, drives the UI, then talks to the app's loopback JSON-RPC daemon.
//
//   npm run build && (cd src-tauri && cargo build --locked)
//   cargo install tauri-driver --locked
//   xvfb-run -a npm run test:e2e-app
//
// Needs: tauri-driver and WebKitWebDriver (apt: webkit2gtk-driver) on PATH, a display
// (xvfb-run), and port 18442 free (the app's daemon uses that fixed port).
// The app runs with HOME and the XDG dirs inside a temp dir, so it never touches real data.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { WebDriver } from "./webdriver.mjs";
import { sha256, startFileServer } from "./fixture-server.mjs";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const appBinary =
  process.env.BYSTRO_APP ?? join(root, "src-tauri", "target", "debug", "bystro-desktop");
const driverPort = Number(process.env.TAURI_DRIVER_PORT ?? 4444);
const nativePort = Number(process.env.NATIVE_DRIVER_PORT ?? 4445);
const RPC = "http://127.0.0.1:18442/";
const APP_ID = "io.github.jswithpreston.Bystro"; // identifier in tauri.conf.json

let tmp, home, saveDir, tokenFile, fileServer, driverProc, wd;
const uiPayload = randomBytes(2 * 1024 * 1024 + 77);
const rpcPayload = randomBytes(1024 * 1024 + 5);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function waitUntil(fn, { timeout, what }) {
  const deadline = Date.now() + timeout;
  let last;
  while (Date.now() < deadline) {
    try {
      const v = await fn();
      if (v) return v;
    } catch (e) {
      last = e;
    }
    await sleep(250);
  }
  throw new Error(`timed out waiting for ${what}${last ? `: ${last.message}` : ""}`);
}

before(async () => {
  assert.ok(existsSync(appBinary), `app binary not found: ${appBinary} (cargo build --locked)`);

  tmp = mkdtempSync(join(tmpdir(), "bystro-app-e2e-"));
  home = join(tmp, "home");
  const config = join(tmp, "xdg-config");
  mkdirSync(home, { recursive: true });
  mkdirSync(config, { recursive: true });
  // Pin the download directory so the test knows where the app saves files.
  const downloads = join(home, "Downloads");
  writeFileSync(join(config, "user-dirs.dirs"), `XDG_DOWNLOAD_DIR="${downloads}"\n`);
  saveDir = join(downloads, "Bystro");
  tokenFile = join(tmp, "xdg-data", APP_ID, "rpc_token");

  fileServer = await startFileServer({ "/ui-file.bin": uiPayload, "/rpc-file.bin": rpcPayload });

  // tauri-driver starts WebKitWebDriver, which starts the app; the env is inherited all the way.
  const env = {
    ...process.env,
    HOME: home,
    XDG_CONFIG_HOME: config,
    XDG_DATA_HOME: join(tmp, "xdg-data"),
    XDG_CACHE_HOME: join(tmp, "xdg-cache"),
    XDG_STATE_HOME: join(tmp, "xdg-state"),
  };
  delete env.XDG_DOWNLOAD_DIR;
  driverProc = spawn(
    "tauri-driver",
    ["--port", String(driverPort), "--native-port", String(nativePort)],
    { env, stdio: ["ignore", "inherit", "inherit"] }
  );
  driverProc.on("error", (e) => console.error("tauri-driver failed to start:", e.message));

  wd = new WebDriver(`http://127.0.0.1:${driverPort}`);
  await waitUntil(() => wd.status(), { timeout: 30_000, what: "tauri-driver /status" });
  await wd.newSession(appBinary);
});

after(async () => {
  try {
    await wd?.deleteSession();
  } catch (e) {
    console.error("deleteSession:", e.message);
  }
  driverProc?.kill();
  await fileServer?.close();
  // The app may still be writing (e.g. a graphics shader cache) as it exits: retry, and never let
  // cleanup of a temp folder fail an otherwise passing run.
  if (tmp) {
    await new Promise((r) => setTimeout(r, 1000));
    try {
      rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
    } catch (e) {
      console.error("temp cleanup skipped:", e.message);
    }
  }
});

test("add a URL through the UI: it completes and the file is byte-identical", async () => {
  const add = await wd.waitFor("xpath", "//button[contains(., 'Add New Download')]", {
    timeout: 60_000,
  });
  await wd.click(add);

  await wd.waitFor("css selector", "#add-url");
  await wd.setInputValue("#add-url", `${fileServer.url}/ui-file.bin`);

  // The Start button enables once the server lookup (size, name, range support) is back.
  const start = await wd.waitFor("xpath", "//button[contains(., 'Start Download')]", {
    check: (id) => wd.isEnabled(id),
  });
  await wd.click(start);

  try {
    await wd.waitFor("css selector", 'li[aria-label="ui-file.bin"] [aria-label="Completed"]', {
      timeout: 60_000,
    });
  } catch (e) {
    // Say what the window showed and what reached disk, so a CI failure is diagnosable.
    const page = await wd
      .execute("return document.body.innerText")
      .catch((err) => `(could not read page: ${err.message})`);
    console.error("PAGE TEXT AT TIMEOUT:\n" + String(page).slice(0, 3000));
    console.error(`SAVE DIR ${saveDir}: ${listDir(saveDir)}`);
    throw e;
  }

  const saved = join(saveDir, "ui-file.bin");
  assert.ok(existsSync(saved), `expected ${saved}; saveDir has: ${listDir(saveDir)}`);
  const bytes = readFileSync(saved);
  assert.equal(bytes.length, uiPayload.length);
  assert.equal(sha256(bytes), sha256(uiPayload));
});

test("the loopback daemon accepts catch_download with the pairing token", async () => {
  const token = readFileSync(tokenFile, "utf8").trim();
  assert.ok(token.length >= 32, "pairing token looks too short");

  const res = await fetch(RPC, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify({
      jsonrpc: "2.0",
      id: 1,
      method: "catch_download",
      params: { url: `${fileServer.url}/rpc-file.bin`, filename: "rpc-file.bin" },
    }),
  });
  assert.equal(res.status, 200);
  const reply = await res.json();
  assert.equal(reply.result?.status, "started", JSON.stringify(reply));

  const saved = join(saveDir, "rpc-file.bin");
  await waitUntil(() => existsSync(saved) && sha256(readFileSync(saved)) === sha256(rpcPayload), {
    timeout: 60_000,
    what: "rpc-file.bin to arrive",
  });
  assert.equal(readFileSync(saved).length, rpcPayload.length);

  // and a wrong token is refused
  const bad = await fetch(RPC, {
    method: "POST",
    headers: { Authorization: "Bearer nope", "Content-Type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 2, method: "ping" }),
  });
  assert.equal(bad.status, 401);
});

function listDir(dir) {
  return existsSync(dir) ? readdirSync(dir).join(", ") || "(empty)" : "(missing)";
}
