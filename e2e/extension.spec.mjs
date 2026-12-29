// INTERNAL harness: Playwright cannot load Firefox add-ons, so this runs the Chromium test
// build of the extension (never released). The shipped Firefox build is tested by
// e2e-firefox/. Real Chromium + the built extension + the real daemon and download engine.
//   npm run build:extension && npm run test:e2e
// Set BYSTRO_DEV_DAEMON to a prebuilt `bystro-dev-daemon` binary to skip `cargo run`.
// Port 18442 must be free (the extension talks to that fixed port).
import { test, expect, chromium } from "@playwright/test";
import { spawn, execFileSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { createServer } from "node:http";
import { mkdtempSync, readdirSync, readFileSync, existsSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const extPath = join(root, "extension", "dist", "chromium-test");
const sha = (b) => createHash("sha256").update(b).digest("hex");

let tmp, fixture, fixtureUrl, payload, daemon, daemonInfo, ctx, worker;
const requests = [];

test.beforeAll(async () => {
  execFileSync("node", [join(root, "extension", "build.mjs")], { stdio: "ignore" });
  tmp = mkdtempSync(join(tmpdir(), "bystro-e2e-"));
  payload = randomBytes(3 * 1024 * 1024 + 123);

  // Fixture site: a page with a download link, plus a range-capable attachment.
  fixture = createServer((req, res) => {
    requests.push({ url: req.url, range: req.headers.range, cookie: req.headers.cookie });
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

  ctx = await chromium.launchPersistentContext(join(tmp, "profile"), {
    headless: false, // real headless mode cannot load extensions; --headless=new can
    args: [
      "--headless=new",
      `--disable-extensions-except=${extPath}`,
      `--load-extension=${extPath}`,
      "--no-sandbox",
    ],
  });
  [worker] = ctx.serviceWorkers();
  worker ??= await ctx.waitForEvent("serviceworker");
});

test.afterAll(async () => {
  await ctx?.close();
  daemon?.kill();
  fixture?.close();
  if (tmp) rmSync(tmp, { recursive: true, force: true });
});

const savedFiles = () => {
  const dir = daemonInfo.saveDir;
  return existsSync(dir) ? readdirSync(dir).filter((f) => !f.endsWith(".part")) : [];
};
const setToken = (token) =>
  worker.evaluate((t) => chrome.storage.local.set({ rpcToken: t }), token);
const browserDownloads = () => worker.evaluate(() => chrome.downloads.search({}));

async function clickDownload() {
  const page = await ctx.newPage();
  await page.goto(fixtureUrl + "/");
  await page.click("#dl");
  return page;
}

test("a paired extension hands a browser download to Bystro and the file arrives intact", async () => {
  await setToken(daemonInfo.token);
  await clickDownload();

  await expect.poll(savedFiles, { timeout: 30_000 }).toEqual(["big.bin"]);
  const saved = readFileSync(join(daemonInfo.saveDir, "big.bin"));
  expect(saved.length).toBe(payload.length);
  expect(sha(saved)).toBe(sha(payload));

  // Bystro fetched it in parallel ranges, and Chrome's own copy was removed.
  expect(requests.filter((r) => r.range).length).toBeGreaterThan(1);
  await expect.poll(async () => (await browserDownloads()).length).toBe(0);
});

test("an unpaired extension leaves the download to the browser", async () => {
  const before = savedFiles().length;
  await setToken("not-the-real-token");
  await clickDownload();

  // Chrome keeps (and finishes) its own download; Bystro saves nothing new.
  await expect
    .poll(async () => (await browserDownloads()).map((d) => d.state), { timeout: 30_000 })
    .toContain("complete");
  expect(savedFiles().length).toBe(before);
});

test("the toolbar badge shows when the extension is not paired", async () => {
  await setToken("not-the-real-token");
  await worker.evaluate(() => refreshStatus());
  expect(await worker.evaluate(() => chrome.action.getBadgeText({}))).toBe("!");
  await setToken(daemonInfo.token);
  await worker.evaluate(() => refreshStatus());
  expect(await worker.evaluate(() => chrome.action.getBadgeText({}))).toBe("");
});
