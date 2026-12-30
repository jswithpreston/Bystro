// Run with: node --test extension/test
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
const L = createRequire(import.meta.url)("../lib.js");

const base = { autoIntercept: true, minFileSize: 1024 * 1024, disabledDomains: [] };

test("normalizeSettings keeps an explicit 0 minimum size", () => {
  assert.equal(L.normalizeSettings({ minFileSize: 0 }).minFileSize, 0);
  assert.equal(L.normalizeSettings({}).minFileSize, L.DEFAULT_SETTINGS.minFileSize);
  assert.equal(
    L.normalizeSettings({ minFileSize: -5 }).minFileSize,
    L.DEFAULT_SETTINGS.minFileSize
  );
  assert.equal(L.normalizeSettings({ autoIntercept: false }).autoIntercept, false);
  assert.equal(L.normalizeSettings({}).sendCookies, false);
});

test("normalizeSettings drops tampered domains", () => {
  const s = L.normalizeSettings({ disabledDomains: ["ok.com", "<img onerror=x>", 5, "a..b"] });
  assert.deepEqual(s.disabledDomains, ["ok.com"]);
});

test("sanitizeSettingsUpdate whitelists keys and validates values", () => {
  const out = L.sanitizeSettingsUpdate({
    autoIntercept: false,
    minFileSize: "2048",
    evil: "x",
    rpcToken: "stolen",
    disabledDomains: ["Example.com", "example.com", "bad domain"],
  });
  assert.deepEqual(out, {
    autoIntercept: false,
    minFileSize: 2048,
    disabledDomains: ["example.com"],
  });
  assert.deepEqual(L.sanitizeSettingsUpdate(null), {});
  assert.deepEqual(L.sanitizeSettingsUpdate({ minFileSize: -1, autoIntercept: "yes" }), {});
});

test("domain list is capped", () => {
  const many = Array.from({ length: 500 }, (_, i) => `d${i}.com`);
  assert.equal(
    L.sanitizeSettingsUpdate({ disabledDomains: many }).disabledDomains.length,
    L.MAX_DISABLED_DOMAINS
  );
});

test("only http(s) URLs are interceptable", () => {
  assert.ok(L.isInterceptableUrl("https://a.com/f.zip"));
  assert.ok(L.isInterceptableUrl("http://a.com/f.zip"));
  for (const u of [
    "blob:https://a.com/uuid",
    "data:text/plain,hi",
    "file:///etc/passwd",
    "ftp://a.com/x",
    "nonsense",
    "",
  ]) {
    assert.equal(L.isInterceptableUrl(u), false, u);
  }
});

test("isDomainDisabled matches the domain and its subdomains only", () => {
  assert.ok(L.isDomainDisabled("https://example.com/x", ["example.com"]));
  assert.ok(L.isDomainDisabled("https://cdn.example.com/x", ["example.com"]));
  assert.equal(L.isDomainDisabled("https://notexample.com/x", ["example.com"]), false);
  assert.equal(L.isDomainDisabled("garbage", ["example.com"]), false);
});

test("fileNameFromPath handles unix and windows paths", () => {
  assert.equal(L.fileNameFromPath("/home/u/Downloads/a.iso"), "a.iso");
  assert.equal(L.fileNameFromPath("C:\\Users\\u\\a.iso"), "a.iso");
  assert.equal(L.fileNameFromPath(""), "");
  assert.equal(L.fileNameFromPath(undefined), "");
});

test("interceptDecision: size handling", () => {
  const item = { url: "https://a.com/f", state: "in_progress" };
  assert.ok(
    L.interceptDecision({ ...item, totalBytes: -1 }, base).intercept,
    "unknown size (-1) is intercepted"
  );
  assert.ok(
    L.interceptDecision({ ...item, totalBytes: 0 }, base).intercept,
    "unknown size (0) is intercepted"
  );
  assert.equal(L.interceptDecision({ ...item, totalBytes: 1000 }, base).intercept, false);
  assert.ok(
    L.interceptDecision({ ...item, totalBytes: 1000 }, { ...base, minFileSize: 0 }).intercept,
    "min 0 means everything"
  );
  assert.ok(L.interceptDecision({ ...item, totalBytes: 5e6 }, base).intercept);
});

test("interceptDecision: other filters", () => {
  const item = { url: "https://a.com/f", totalBytes: 5e6, state: "in_progress" };
  assert.equal(L.interceptDecision(item, { ...base, autoIntercept: false }).intercept, false);
  assert.equal(L.interceptDecision(item, { ...base, disabledDomains: ["a.com"] }).intercept, false);
  assert.equal(L.interceptDecision({ ...item, state: "complete" }, base).intercept, false);
  assert.equal(
    L.interceptDecision({ ...item, url: "blob:https://a.com/x" }, base).intercept,
    false
  );
  // the post-redirect URL decides the scheme/domain
  assert.equal(
    L.interceptDecision(
      { ...item, finalUrl: "https://x.org/f", url: "https://a.com/f" },
      { ...base, disabledDomains: ["a.com"] }
    ).intercept,
    true
  );
});

test("buildCatchParams never sends a size and omits empty values", () => {
  const p = L.buildCatchParams({
    url: "https://a.com/f",
    filename: "",
    referrer: "https://a.com/",
    cookies: "",
    userAgent: "UA",
  });
  assert.deepEqual(p, { url: "https://a.com/f", referrer: "https://a.com/", user_agent: "UA" });
  assert.equal("size" in p, false);
});

const res = (status, body) => ({
  ok: status >= 200 && status < 300,
  status,
  json: async () => body,
});

test("rpc maps daemon responses to states and sends the bearer token", async () => {
  let seen;
  const ok = await L.rpc("ping", {}, "tok", async (url, init) => {
    seen = { url, init };
    return res(200, { jsonrpc: "2.0", result: "pong", id: 1 });
  });
  assert.equal(ok.state, "ok");
  assert.equal(ok.result, "pong");
  assert.equal(seen.url, L.RPC_URL);
  assert.equal(seen.init.headers.Authorization, "Bearer tok");
  assert.equal(seen.init.headers["Content-Type"], "application/json");

  let noAuth;
  await L.rpc("ping", {}, "", async (u, init) => ((noAuth = init), res(401, { error: "x" })));
  assert.equal("Authorization" in noAuth.headers, false);

  assert.equal(
    (await L.rpc("ping", {}, "t", async () => res(401, { error: "x" }))).state,
    "unauthorized"
  );
  assert.equal(
    (
      await L.rpc("ping", {}, "t", async () => {
        throw new TypeError("Failed to fetch");
      })
    ).state,
    "unreachable"
  );
  assert.equal(
    (await L.rpc("ping", {}, "t", async () => res(403, { error: "invalid Host header" }))).state,
    "error"
  );
  const rpcErr = await L.rpc("catch_download", {}, "t", async () =>
    res(200, { error: { code: -32602, message: "bad url" } })
  );
  assert.deepEqual([rpcErr.state, rpcErr.message], ["error", "bad url"]);
});

test("confirmMode defaults to browser; minFileSize defaults to 0", () => {
  assert.equal(L.DEFAULT_SETTINGS.confirmMode, "browser");
  assert.equal(L.DEFAULT_SETTINGS.minFileSize, 0);
  assert.equal(L.normalizeSettings({}).confirmMode, "browser");
  assert.equal(L.normalizeSettings({}).minFileSize, 0);
  assert.equal(L.normalizeSettings({ minFileSize: 1048576 }).minFileSize, 1048576);
});

test("normalizeSettings keeps the three confirm modes and maps anything else to browser", () => {
  for (const m of ["browser", "app", "off"])
    assert.equal(L.normalizeSettings({ confirmMode: m }).confirmMode, m);
  assert.equal(L.normalizeSettings({ confirmMode: "x" }).confirmMode, "browser");
  assert.equal(L.normalizeSettings({ confirmMode: true }).confirmMode, "browser");
});

test("a legacy askBeforeDownload:false becomes confirmMode off; an explicit mode wins", () => {
  assert.equal(L.normalizeSettings({ askBeforeDownload: false }).confirmMode, "off");
  assert.equal(L.normalizeSettings({ askBeforeDownload: true }).confirmMode, "browser");
  assert.equal(
    L.normalizeSettings({ askBeforeDownload: false, confirmMode: "app" }).confirmMode,
    "app"
  );
  assert.equal("askBeforeDownload" in L.normalizeSettings({}), false);
});

test("sanitizeSettingsUpdate accepts confirmMode only as one of the three modes", () => {
  assert.deepEqual(L.sanitizeSettingsUpdate({ confirmMode: "app" }), { confirmMode: "app" });
  assert.deepEqual(L.sanitizeSettingsUpdate({ confirmMode: "off" }), { confirmMode: "off" });
  assert.deepEqual(L.sanitizeSettingsUpdate({ confirmMode: "nope" }), {});
  assert.deepEqual(L.sanitizeSettingsUpdate({ confirmMode: true }), {});
  assert.deepEqual(L.sanitizeSettingsUpdate({ askBeforeDownload: false }), {});
});

test("buildCatchParams sends confirm only for browser or app (true means app)", () => {
  const u = "https://a.com/f";
  assert.equal(L.buildCatchParams({ url: u, confirm: "browser" }).confirm, "browser");
  assert.equal(L.buildCatchParams({ url: u, confirm: "app" }).confirm, "app");
  assert.equal(L.buildCatchParams({ url: u, confirm: true }).confirm, "app");
  for (const c of [undefined, false, "off", "yes", ""])
    assert.equal("confirm" in L.buildCatchParams({ url: u, confirm: c }), false);
});

test("interceptDecision with the default settings takes a tiny file", () => {
  const s = L.normalizeSettings({});
  const item = { url: "https://a.com/f.zip", state: "in_progress", totalBytes: 10 };
  assert.ok(L.interceptDecision(item, s).intercept);
});

// ---- ensureBystroRunning -----------------------------------------------------------------

function fakeEnv(states) {
  let t = 0;
  let pings = 0;
  let launches = 0;
  return {
    stats: () => ({ pings, launches, t }),
    deps: {
      ping: async () => ({ state: states[Math.min(pings++, states.length - 1)] }),
      launch: async () => {
        launches++;
      },
      sleep: async (ms) => {
        t += ms;
      },
      now: () => t,
    },
  };
}

test("ensureBystroRunning: already up does not launch", async () => {
  const e = fakeEnv(["ok"]);
  assert.deepEqual(await L.ensureBystroRunning(e.deps), { ok: true, launched: false });
  assert.equal(e.stats().launches, 0);
});

test("ensureBystroRunning: unauthorized counts as up", async () => {
  const e = fakeEnv(["unauthorized"]);
  assert.deepEqual(await L.ensureBystroRunning(e.deps), { ok: true, launched: false });
  assert.equal(e.stats().launches, 0);
});

test("ensureBystroRunning: comes up after a few polls, launching once", async () => {
  const e = fakeEnv(["unreachable", "unreachable", "unreachable", "unreachable", "ok"]);
  assert.deepEqual(await L.ensureBystroRunning(e.deps), { ok: true, launched: true });
  assert.equal(e.stats().launches, 1);
});

test("ensureBystroRunning: times out when it never comes up", async () => {
  const e = fakeEnv(["unreachable"]);
  const r = await L.ensureBystroRunning({ ...e.deps, timeoutMs: 5000, pollMs: 500 });
  assert.deepEqual(r, { ok: false, launched: true, reason: "timeout" });
  assert.equal(e.stats().launches, 1);
  assert.ok(e.stats().t >= 5000);
});

test("autoLaunch defaults to true and is sanitized", () => {
  assert.equal(L.DEFAULT_SETTINGS.autoLaunch, true);
  assert.equal(L.normalizeSettings({}).autoLaunch, true);
  assert.equal(L.normalizeSettings({ autoLaunch: false }).autoLaunch, false);
  assert.deepEqual(L.sanitizeSettingsUpdate({ autoLaunch: false }), { autoLaunch: false });
  assert.deepEqual(L.sanitizeSettingsUpdate({ autoLaunch: "no" }), {});
});
