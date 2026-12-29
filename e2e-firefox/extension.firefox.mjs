// REAL Firefox (headless) + the shipped Firefox build of the extension + the real daemon.
//   npm run build:extension && npm run test:e2e-firefox
// Independent of Playwright (which cannot load Firefox add-ons): uses selenium-webdriver
// with geckodriver and installs the build as a temporary add-on.
//
// How the extension is paired without poking storage from outside (impossible in Firefox):
// the profile pre-assigns the add-on a fixed moz-extension UUID (pref
// extensions.webextensions.uuids), so the test can open the real options page and type the
// token into the real "Connect" field, exactly as a user would. For the "wrong token" case
// the test runs a one-line chrome.storage.local.set inside the options page (extension
// context), because the UI refuses to save a token the daemon rejects.
//
// If something already listens on 18442 (e.g. the desktop app), run the whole thing in a private
// network namespace: unshare -rn sh -c 'ip link set lo up && npm run test:e2e-firefox'
// (fetch the driver once outside it, because the namespace has no internet).
// Set GECKODRIVER_VERSION (e.g. 0.37.1) to pin the driver. Set BYSTRO_DEV_DAEMON to a prebuilt `bystro-dev-daemon`, and FIREFOX_BIN to override
// the Firefox binary. Port 18442 must be free.
import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { createServer } from "node:http";
import {
  mkdtempSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  existsSync,
  rmSync,
  statSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Builder, By, until } from "selenium-webdriver";
import firefox from "selenium-webdriver/firefox.js";
import { download as downloadGeckodriver } from "geckodriver";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const extPath = join(root, "extension", "dist", "firefox");
const ADDON_ID = "bystro@prestron.org";
const EXT_UUID = "7f3b6a52-2c1e-4b8e-9a53-0d1e5f6a7b89";
const sha = (b) => createHash("sha256").update(b).digest("hex");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

let tmp, fixtureUrl, payload, daemon, daemonInfo, driver, fixture, ffDownloadDir;
const requests = [];

async function poll(fn, check, timeout = 30_000) {
  const end = Date.now() + timeout;
  let last;
  while (Date.now() < end) {
    last = await fn();
    if (check(last)) return last;
    await sleep(250);
  }
  throw new Error(`timed out waiting; last value: ${JSON.stringify(last)}`);
}

before(async () => {
  execFileSync("node", [join(root, "extension", "build.mjs")], { stdio: "ignore" });
  tmp = mkdtempSync(join(tmpdir(), "bystro-ff-e2e-"));
  ffDownloadDir = join(tmp, "firefox-downloads");
  mkdirSync(ffDownloadDir);
  payload = randomBytes(3 * 1024 * 1024 + 123);

  fixture = createServer((req, res) => {
    requests.push({ url: req.url, range: req.headers.range });
    if (req.url === "/") {
      res.setHeader("Content-Type", "text/html");
      return res.end('<a id="dl" href="/get?id=7">download</a>');
    }
    const head = {
      "Content-Type": "application/octet-stream",
      "Content-Disposition": 'attachment; filename="big.bin"',
      "Accept-Ranges": "bytes",
      ETag: '"e2e"',
    };
    const m = /bytes=(\d+)-(\d+)?/.exec(req.headers.range || "");
    if (m) {
      const a = Number(m[1]);
      const e = Math.min(m[2] ? Number(m[2]) : payload.length - 1, payload.length - 1);
      res.writeHead(206, {
        ...head,
        "Content-Range": `bytes ${a}-${e}/${payload.length}`,
        "Content-Length": e - a + 1,
      });
      return res.end(payload.subarray(a, e + 1));
    }
    res.writeHead(200, { ...head, "Content-Length": payload.length });
    if (req.method === "HEAD") return res.end();
    res.end(payload);
  });
  await new Promise((r) => fixture.listen(0, "127.0.0.1", r));
  fixtureUrl = `http://127.0.0.1:${fixture.address().port}`;

  const bin = process.env.BYSTRO_DEV_DAEMON;
  const [cmd, args] = bin
    ? [bin, [join(tmp, "data")]]
    : [
        "cargo",
        [
          "run",
          "--quiet",
          "--manifest-path",
          join(root, "src-tauri", "Cargo.toml"),
          "--features",
          "dev-daemon",
          "--bin",
          "bystro-dev-daemon",
          "--",
          join(tmp, "data"),
        ],
      ];
  daemon = spawn(cmd, args, { stdio: ["ignore", "pipe", "inherit"] });
  daemonInfo = await new Promise((resolve, reject) => {
    let buf = "";
    daemon.stdout.on("data", (d) => {
      buf += d;
      const line = buf.split("\n").find((l) => l.startsWith("{"));
      if (line) resolve(JSON.parse(line));
    });
    daemon.on("exit", (c) => reject(new Error(`daemon exited early (${c})`)));
    setTimeout(() => reject(new Error("daemon did not start in time")), 240_000);
  });

  const options = new firefox.Options();
  options.addArguments("-headless");
  if (process.env.FIREFOX_BIN) options.setBinary(process.env.FIREFOX_BIN);
  options.setPreference("extensions.webextensions.uuids", JSON.stringify({ [ADDON_ID]: EXT_UUID }));
  options.setPreference("browser.download.folderList", 2);
  options.setPreference("browser.download.dir", ffDownloadDir);
  options.setPreference("browser.download.useDownloadDir", true);
  options.setPreference("browser.download.always_ask_before_handling_new_types", false);
  options.setPreference("browser.download.alwaysOpenPanel", false);
  // The npm `geckodriver` package fetches (and caches) the driver binary. Set
  // GECKODRIVER_VERSION to pin it and to avoid the "latest" lookup when offline.
  const geckodriver = await downloadGeckodriver();
  driver = await new Builder()
    .forBrowser("firefox")
    .setFirefoxOptions(options)
    .setFirefoxService(
      new firefox.ServiceBuilder(geckodriver).addArguments("--allow-system-access")
    )
    .build();
  await driver.installAddon(extPath, true);
  webTab = await driver.getWindowHandle();
});

after(async () => {
  await driver?.quit().catch(() => {});
  daemon?.kill();
  fixture?.close();
  if (tmp) rmSync(tmp, { recursive: true, force: true });
});

// WebDriver refuses `get("moz-extension://...")`, so open extension pages the way the browser
// UI does: through the privileged chrome context, in a new tab that we then switch to.
async function openExtensionPage(url) {
  const before = new Set(await driver.getAllWindowHandles());
  await driver.setContext(firefox.Context.CHROME);
  try {
    await driver.executeScript(
      `const tab = gBrowser.addTab(arguments[0], {
         triggeringPrincipal: Services.scriptSecurityManager.getSystemPrincipal(),
       });
       gBrowser.selectedTab = tab;`,
      url
    );
  } finally {
    await driver.setContext(firefox.Context.CONTENT);
  }
  let handle;
  await poll(
    async () => (await driver.getAllWindowHandles()).filter((h) => !before.has(h)),
    (n) => (handle = n[0]) !== undefined,
    10_000
  );
  await driver.switchTo().window(handle);
}
// Opens the options page in a fresh tab and closes the previous extension tab, if any.
let extTab, webTab;
async function gotoOptions() {
  if (extTab) {
    await driver.switchTo().window(extTab);
    await driver.close();
    await driver.switchTo().window((await driver.getAllWindowHandles())[0]);
  }
  await openExtensionPage(optionsUrl);
  extTab = await driver.getWindowHandle();
}
const optionsUrl = `moz-extension://${EXT_UUID}/options.html`;
const savedFiles = () => {
  const dir = daemonInfo.saveDir;
  return existsSync(dir) ? readdirSync(dir).filter((f) => !f.endsWith(".part")) : [];
};
const ffFiles = () => readdirSync(ffDownloadDir).filter((f) => !f.endsWith(".part"));

// Runs inside the extension's options page, so `browser`/`chrome` are the add-on's own APIs.
async function inExtension(fn, ...args) {
  await gotoOptions();
  return driver.executeAsyncScript(
    `const done = arguments[arguments.length - 1];
     const args = Array.prototype.slice.call(arguments, 0, -1);
     (async () => (${fn.toString()}).apply(null, args))().then(done, (e) => done({ __err: String(e) }));`,
    ...args
  );
}
const browserDownloads = () => inExtension(() => chrome.downloads.search({}));

async function pairViaOptionsUi(token) {
  await gotoOptions();
  await driver.findElement(By.id("token-input")).sendKeys(token);
  await driver.findElement(By.id("pair-btn")).click();
  return driver.findElement(By.id("pair-status"));
}

async function clickDownload() {
  await driver.switchTo().window(webTab);
  await driver.get(fixtureUrl + "/");
  await driver.wait(until.elementLocated(By.id("dl")), 10_000);
  await driver.findElement(By.id("dl")).click();
}

test("the options page loads from the temporary add-on", async () => {
  await gotoOptions();
  await driver.wait(until.elementLocated(By.id("token-input")), 15_000);
});

test("pairing through the options page UI stores the token", async () => {
  const status = await pairViaOptionsUi(daemonInfo.token);
  await driver.wait(until.elementTextContains(status, "Paired"), 15_000);
  const stored = await inExtension(
    async () => (await chrome.storage.local.get("rpcToken")).rpcToken
  );
  assert.equal(stored, daemonInfo.token);
});

test("a paired extension hands a Firefox download to Bystro and the file arrives intact", async () => {
  await clickDownload();
  await poll(
    async () => savedFiles(),
    (f) => f.length === 1 && f[0] === "big.bin",
    60_000
  );
  const saved = readFileSync(join(daemonInfo.saveDir, "big.bin"));
  assert.equal(saved.length, payload.length);
  assert.equal(sha(saved), sha(payload));

  // Bystro fetched it in parallel ranges, and Firefox's own copy was cancelled and removed.
  assert.ok(requests.filter((r) => r.range).length > 1, "expected ranged requests from Bystro");
  await poll(browserDownloads, (d) => Array.isArray(d) && d.length === 0);
  await sleep(1000);
  assert.deepEqual(ffFiles(), [], "Firefox must not keep its own copy");
});

test("an unpaired extension leaves the download to Firefox", async () => {
  const before = savedFiles().length;
  await inExtension((t) => chrome.storage.local.set({ rpcToken: t }), "not-the-real-token");
  await clickDownload();
  // Judge by what reached disk, not by Firefox's download list: on some runners the list stays
  // empty even though Firefox saved the file.
  try {
    await poll(
      async () => ffFiles(),
      (f) => f.length === 1 && statSync(join(ffDownloadDir, f[0])).size === payload.length,
      60_000
    );
  } catch (e) {
    const list = await browserDownloads().catch((err) => `(could not read: ${err.message})`);
    console.error("FIREFOX DOWNLOAD LIST:", JSON.stringify(list));
    console.error("FIREFOX DIR:", JSON.stringify(readdirSync(ffDownloadDir)));
    console.error("BYSTRO SAVE DIR:", JSON.stringify(savedFiles()));
    console.error("FIXTURE REQUESTS:", JSON.stringify(requests.slice(-8)));
    throw e;
  }
  assert.equal(savedFiles().length, before, "Bystro must save nothing new");
  const got = ffFiles();
  assert.equal(got.length, 1);
  assert.equal(sha(readFileSync(join(ffDownloadDir, got[0]))), sha(payload));
});
