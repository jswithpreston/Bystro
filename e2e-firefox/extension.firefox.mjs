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
// The popup ("Download this page" / "Find downloads") is driven the same way: it is opened as a
// normal tab at popup.html?tabId=N. TEST SEAM: popup.js honours ?tabId only when
// chrome.tabs.getCurrent() returns a tab (i.e. the popup is not a real toolbar popup). A real
// toolbar click also grants "activeTab"; the test reproduces exactly that grant from the
// privileged context (extension.tabManager.addActiveTabPermission), so the page is scanned with
// activeTab only and the extension has no broad host permission here either.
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
import { DatabaseSync } from "node:sqlite";
import { Builder, By, until } from "selenium-webdriver";
import firefox from "selenium-webdriver/firefox.js";
import { download as downloadGeckodriver } from "geckodriver";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const extPath = join(root, "extension", "dist", "firefox");
const ADDON_ID = "bystro@jswithpreston.github.io";
const EXT_UUID = "7f3b6a52-2c1e-4b8e-9a53-0d1e5f6a7b89";
const sha = (b) => createHash("sha256").update(b).digest("hex");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

let tmp, fixtureUrl, payload, small, movie, daemon, daemonInfo, driver, fixture, ffDownloadDir;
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
  small = randomBytes(200 * 1024 + 7);
  movie = randomBytes(1200 * 1024 + 11);

  fixture = createServer((req, res) => {
    requests.push({ url: req.url, range: req.headers.range });
    if (req.url === "/page") {
      res.setHeader("Content-Type", "text/html");
      return res.end(`<!doctype html><title>fixture</title><body>
<a href="/files/plain.bin">plain</a>
<a href="/about.html">not a download</a>
<a href="magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Fixture+Magnet">magnet</a>
<a href="ftp://127.0.0.1:1/pub/disk.iso">ftp</a>
<a href="/x/linux.torrent">torrent</a>
<video src="/v/clip.mp4"></video>
<video id="b"></video>
<script>document.getElementById("b").src = URL.createObjectURL(new Blob(["x"], { type: "video/mp4" }));</script>`);
    }
    if (req.url === "/videos") {
      res.setHeader("Content-Type", "text/html");
      return res.end(
        '<!doctype html><title>videos</title><body><video src="/v/movie.mp4" preload="auto" muted width="640" height="360"></video>'
      );
    }
    if (req.url === "/v/movie.mp4") {
      res.writeHead(200, { "Content-Type": "video/mp4", "Content-Length": movie.length });
      return res.end(req.method === "HEAD" ? undefined : movie);
    }
    if (req.url === "/files/plain.bin" || req.url === "/v/clip.mp4") {
      res.writeHead(200, {
        "Content-Type": "application/octet-stream",
        "Content-Length": small.length,
      });
      return res.end(req.method === "HEAD" ? undefined : small);
    }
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
  // A headless run cannot click the permission prompt, so optional permissions are granted
  // without one. The request itself still goes through the real permissions.request().
  options.setPreference("extensions.webextOptionalPermissionPrompts", false);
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
async function gotoExtPage(url) {
  if (extTab) {
    await driver.switchTo().window(extTab);
    await driver.close();
    await driver.switchTo().window((await driver.getAllWindowHandles())[0]);
  }
  await openExtensionPage(url);
  extTab = await driver.getWindowHandle();
}
const gotoOptions = () => gotoExtPage(optionsUrl);
const optionsUrl = `moz-extension://${EXT_UUID}/options.html`;
const savedFiles = () => {
  const dir = daemonInfo.saveDir;
  return existsSync(dir) ? readdirSync(dir).filter((f) => !f.endsWith(".part")) : [];
};
const ffFiles = () => readdirSync(ffDownloadDir).filter((f) => !f.endsWith(".part"));

// Runs inside the extension's options page, so `browser`/`chrome` are the add-on's own APIs.
async function inExtension(fn, ...args) {
  await gotoOptions();
  // The page can still be loading right after navigation (slower CI runners): wait until the
  // extension APIs exist before running anything in it.
  await driver.wait(
    async () => driver.executeScript("return typeof chrome !== 'undefined' && !!chrome.storage"),
    20_000,
    "the extension page never got its chrome.* APIs"
  );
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

// The default confirm mode ("browser") opens a popup window; tests that are not about it turn it off.
const setConfirmMode = (mode) =>
  inExtension((m) => chrome.storage.sync.set({ confirmMode: m }), mode);

test("a paired extension hands a Firefox download to Bystro and the file arrives intact", async () => {
  await setConfirmMode("off");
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

// ---- confirm popup (IDM style) -----------------------------------------------------------

const allRows = () => {
  const db = new DatabaseSync(join(tmp, "data", "bystro.db"), { readOnly: true });
  try {
    return db.prepare("SELECT url, name FROM downloads").all();
  } finally {
    db.close();
  }
};
const partials = () =>
  existsSync(daemonInfo.saveDir)
    ? readdirSync(daemonInfo.saveDir).filter((f) => f.endsWith(".part") || f.includes(".bystro"))
    : [];

// Clicks the fixture download in the web tab and returns once the confirm popup window is open
// and focused by the driver. Returns the popup handle.
async function openConfirmPopup() {
  await setConfirmMode("browser");
  await driver.switchTo().window(webTab);
  const known = new Set(await driver.getAllWindowHandles());
  await clickDownload();
  let handle;
  await poll(
    async () => (await driver.getAllWindowHandles()).filter((h) => !known.has(h)),
    (n) => (handle = n[0]) !== undefined,
    20_000
  );
  await driver.switchTo().window(handle);
  await driver.wait(
    until.elementTextContains(driver.findElement(By.id("name")), "big.bin"),
    20_000
  );
  assert.match(await driver.getCurrentUrl(), /confirm\.html\?id=[0-9a-f-]{36}$/);
  assert.equal(await driver.findElement(By.id("bar")).getAttribute("role"), "progressbar");
  assert.match(await driver.findElement(By.id("host")).getText(), /^127\.0\.0\.1:\d+$/);
  return handle;
}

test("the confirm popup opens in front, shows the running download, and Cancel deletes everything", async () => {
  const filesBefore = savedFiles();
  const rowsBefore = allRows().length;
  const popup = await openConfirmPopup();
  // The download is already running in Bystro when the popup opens.
  await poll(
    async () => allRows().length,
    (n) => n === rowsBefore + 1,
    20_000
  );
  await driver.findElement(By.id("cancel")).click();
  await poll(
    async () => (await driver.getAllWindowHandles()).includes(popup),
    (open) => !open,
    15_000
  ).catch(() => {});
  await driver.switchTo().window(webTab);
  await poll(
    async () => allRows().length,
    (n) => n === rowsBefore,
    20_000
  );
  await poll(
    async () => [savedFiles(), partials()],
    ([f, p]) => f.length === filesBefore.length && p.length === 0,
    20_000
  );
  assert.deepEqual(savedFiles(), filesBefore);
  await poll(browserDownloads, (d) => Array.isArray(d) && d.length === 0);
  await sleep(500);
  assert.deepEqual(ffFiles(), [], "Firefox must not keep a stray file");
});

test("the confirm popup's Start download keeps the download and the file arrives intact", async () => {
  const filesBefore = savedFiles();
  const rowsBefore = allRows().length;
  const popup = await openConfirmPopup();
  await driver.findElement(By.id("start")).click();
  await poll(
    async () => (await driver.getAllWindowHandles()).includes(popup),
    (open) => !open,
    15_000
  ).catch(() => {});
  await driver.switchTo().window(webTab);
  const fresh = await poll(
    async () => savedFiles().filter((f) => !filesBefore.includes(f)),
    (f) => f.length === 1,
    60_000
  );
  await poll(
    async () => statSync(join(daemonInfo.saveDir, fresh[0])).size,
    (n) => n === payload.length,
    60_000
  );
  assert.equal(sha(readFileSync(join(daemonInfo.saveDir, fresh[0]))), sha(payload));
  assert.equal(allRows().length, rowsBefore + 1);
  await sleep(500);
  assert.deepEqual(ffFiles(), [], "Firefox must not keep its own copy");
  await setConfirmMode("off");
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

// ---- popup: current page features -------------------------------------------------------

// Navigates the web tab to the fixture page and returns the extension's tab id for it, after
// granting activeTab exactly as a toolbar click would.
async function prepareFixtureTab(path = "/page") {
  await driver.switchTo().window(webTab);
  await driver.get(fixtureUrl + path);
  await driver.wait(until.elementLocated(By.css("video")), 10_000);
  await driver.setContext(firefox.Context.CHROME);
  try {
    return await driver.executeScript(
      `const policy = WebExtensionPolicy.getByID(arguments[0]);
       const tab = gBrowser.tabs.find((t) => t.linkedBrowser.currentURI.spec.endsWith(arguments[1]));
       if (!tab) throw new Error("fixture tab not found");
       policy.extension.tabManager.addActiveTabPermission(tab);
       return policy.extension.tabManager.getWrapper(tab).id;`,
      ADDON_ID,
      path
    );
  } finally {
    await driver.setContext(firefox.Context.CONTENT);
  }
}

const rows = () => {
  const db = new DatabaseSync(join(tmp, "data", "bystro.db"), { readOnly: true });
  try {
    return db.prepare("SELECT url, kind, name FROM downloads").all();
  } finally {
    db.close();
  }
};
const textOf = (id) => driver.findElement(By.id(id)).getText();

test("popup 'Find downloads' lists the page's files and sends the selection to Bystro", async () => {
  // Paired again (the earlier test of this file may have changed the token).
  await inExtension((t) => chrome.storage.local.set({ rpcToken: t }), daemonInfo.token);
  const tabId = await prepareFixtureTab();
  await gotoExtPage(`moz-extension://${EXT_UUID}/popup.html?tabId=${tabId}`);

  await driver.wait(async () => (await textOf("status-text")).includes("Connected"), 15_000);
  await driver.wait(async () => await driver.findElement(By.id("find-btn")).isEnabled(), 10_000);
  await driver.findElement(By.id("find-btn")).click();
  await driver.wait(
    async () => (await driver.findElements(By.css("#found-list li"))).length === 5,
    15_000
  );

  // The blob: video is reported as skipped, not listed.
  assert.match(await textOf("find-summary"), /1 blob:\/data: media item\(s\) skipped/);
  const listed = [];
  for (const li of await driver.findElements(By.css("#found-list li"))) {
    listed.push({
      name: await li.findElement(By.css(".name")).getText(),
      type: await li.findElement(By.css(".badge")).getText(),
    });
  }
  const types = Object.fromEntries(listed.map((l) => [l.name, l.type]));
  assert.deepEqual(types, {
    "plain.bin": "file",
    "Fixture Magnet": "magnet",
    "disk.iso": "ftp",
    "linux.torrent": "torrent",
    "clip.mp4": "video",
  });

  await driver.findElement(By.id("select-all")).click();
  assert.equal(await textOf("send-selected"), "Send 5 to Bystro");
  await driver.findElement(By.id("send-selected")).click();
  await driver.wait(
    async () => {
      const r = await driver.findElements(By.css("#found-list .result"));
      const t = await Promise.all(r.map((e) => e.getText()));
      return t.length === 5 && t.every((x) => x === "queued");
    },
    30_000,
    "every item should show 'queued'"
  );

  // Real files arrived byte-identical for the two plain links.
  await poll(
    async () => savedFiles(),
    (f) => f.includes("plain.bin") && f.includes("clip.mp4"),
    60_000
  );
  for (const n of ["plain.bin", "clip.mp4"])
    assert.equal(sha(readFileSync(join(daemonInfo.saveDir, n))), sha(small), n);

  // The other kinds were accepted and created with the right backend.
  const byUrl = Object.fromEntries(rows().map((r) => [r.url, r.kind]));
  assert.equal(byUrl["ftp://127.0.0.1:1/pub/disk.iso"], "ftp");
  assert.equal(byUrl[`${fixtureUrl}/x/linux.torrent`], "torrent");
  const magnet = rows().find((r) => r.url.startsWith("magnet:"));
  assert.equal(magnet.kind, "magnet");
});

test("popup 'Download this page' sends the page address", async () => {
  const tabId = await prepareFixtureTab();
  await gotoExtPage(`moz-extension://${EXT_UUID}/popup.html?tabId=${tabId}`);
  const btn = await driver.findElement(By.id("page-btn"));
  await driver
    .wait(async () => btn.isEnabled(), 15_000)
    .catch(async (e) => {
      throw new Error(
        `${e.message}; status="${await textOf("status-text")}" reason="${await textOf("page-reason")}" url="${await textOf("page-url")}"`
      );
    });
  await btn.click();
  await driver.wait(async () => (await textOf("page-reason")).includes("Page sent"), 15_000);
  assert.ok(
    rows().some((r) => r.url === fixtureUrl + "/page"),
    "page URL reached the daemon"
  );
});

test("an unpaired extension disables 'Download this page' with a reason", async () => {
  await inExtension((t) => chrome.storage.local.set({ rpcToken: t }), "not-the-real-token");
  const tabId = await prepareFixtureTab();
  await gotoExtPage(`moz-extension://${EXT_UUID}/popup.html?tabId=${tabId}`);
  // The popup fills this in only after it has asked the daemon about the token; on a slow runner
  // the element or its text is not there yet, so a missing element means "keep waiting".
  await driver.wait(
    async () => {
      try {
        return (await textOf("page-reason")).includes("not paired");
      } catch {
        return false;
      }
    },
    30_000,
    "the popup never explained why 'Download this page' is disabled"
  );
  assert.equal(await driver.findElement(By.id("page-btn")).isEnabled(), false);
});

test("video detection: the toggle asks for permission, the popup lists the video seen on the page, and Download sends it", async () => {
  await inExtension((t) => chrome.storage.local.set({ rpcToken: t }), daemonInfo.token);

  // Off by default, nothing registered.
  assert.equal(
    await inExtension(() => chrome.scripting.getRegisteredContentScripts().then((r) => r.length)),
    0
  );

  // Turn it on through the real settings toggle (which calls permissions.request).
  await gotoOptions();
  await driver.wait(until.elementLocated(By.id("toggle-detect")), 10_000);
  await driver.findElement(By.id("toggle-detect")).click();
  await poll(
    async () =>
      inExtension(async () => ({
        granted: await chrome.permissions.contains({ origins: ["<all_urls>"] }),
        on: (await chrome.storage.sync.get("detectMedia")).detectMedia === true,
      })),
    (r) => r.granted && r.on,
    15_000
  );
  // The Download-button content script gets registered once both are true.
  await poll(
    async () =>
      inExtension(() =>
        chrome.scripting.getRegisteredContentScripts().then((r) => r.map((x) => x.id))
      ),
    (ids) => ids.includes("bystro-video-button"),
    15_000
  );

  // A page that plays a 1.2 MB video: the worker sees the response and the popup lists it.
  const tabId = await prepareFixtureTab("/videos");
  await gotoExtPage(`moz-extension://${EXT_UUID}/popup.html?tabId=${tabId}`);
  await driver.wait(async () => (await textOf("status-text")).includes("Connected"), 15_000);
  await driver.wait(
    async () => (await driver.findElements(By.css("#media-list li"))).length >= 1,
    20_000,
    "the popup never listed the video the page loaded"
  );
  await driver.findElement(By.id("media-summary")).click(); // the list is collapsed by default
  const row = await driver.findElement(By.css("#media-list li"));
  assert.equal(await row.findElement(By.css(".name")).getText(), "movie.mp4");
  assert.match(await row.findElement(By.css(".badge")).getText(), /1\.2 MB/);

  await row.findElement(By.css("button")).click();
  await poll(
    async () => savedFiles(),
    (f) => f.includes("movie.mp4"),
    60_000
  );
  assert.equal(sha(readFileSync(join(daemonInfo.saveDir, "movie.mp4"))), sha(movie));

  // Turning it off again unregisters the script and gives the permission back.
  await gotoOptions();
  await driver.wait(until.elementLocated(By.id("toggle-detect")), 10_000);
  await driver.findElement(By.id("toggle-detect")).click();
  await poll(
    async () =>
      inExtension(() => chrome.scripting.getRegisteredContentScripts().then((r) => r.length)),
    (n) => n === 0,
    15_000
  );
  assert.equal(
    await inExtension(() => chrome.permissions.contains({ origins: ["<all_urls>"] })),
    false
  );
});
