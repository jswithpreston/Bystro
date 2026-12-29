import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { JSDOM } from "jsdom";

const require = createRequire(import.meta.url);
const S = require("../pagescan.js");
const L = require("../lib.js");

const PAGE = "https://site.example/dir/index.html";
const HTML = `<!doctype html><title>t</title><body>
<a href="/files/app.zip">Zip</a>
<a href="/files/app.zip#frag">dup with fragment</a>
<a href="https://cdn.example/big.tar.gz">tar</a>
<a href="/get?id=7" download>by attribute</a>
<a href="/about.html">not a download</a>
<a href="magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Cool+Thing">m</a>
<a href="/x/linux.torrent">t</a>
<a href="ftp://ftp.example/pub/disk.iso">ftp</a>
<a href="https://drive.google.com/file/d/abc/view">drive</a>
<a href="https://www.dropbox.com/s/xyz/f.bin?dl=0">dropbox</a>
<a href="javascript:alert(1)">js</a>
<a href="mailto:a@b.c">mail</a>
<a href="file:///etc/passwd">local</a>
<a href="/pkg/tool.AppImage">appimage</a>
<video src="/v/clip.mp4"></video>
<video src="blob:https://site.example/123"></video>
<audio><source src="/a/song.mp3"><source src="data:audio/mp3;base64,AAAA"></audio>
<video><source src="/v/stream"></video>
</body>`;

function collect(html = HTML) {
  const dom = new JSDOM(html, { url: PAGE });
  const saved = { document: globalThis.document, location: globalThis.location };
  globalThis.document = dom.window.document;
  globalThis.location = dom.window.location;
  try {
    return S.collectRaw();
  } finally {
    globalThis.document = saved.document;
    globalThis.location = saved.location;
  }
}

test("collects and classifies the page's download candidates", () => {
  const out = S.processRaw(collect());
  const by = Object.fromEntries(out.items.map((i) => [i.url, i]));
  assert.equal(by["https://site.example/files/app.zip"].type, "file");
  assert.equal(by["https://cdn.example/big.tar.gz"].name, "big.tar.gz");
  assert.equal(by["https://site.example/get?id=7"].type, "file"); // a[download]
  assert.equal(by["https://site.example/x/linux.torrent"].type, "torrent");
  assert.equal(by["ftp://ftp.example/pub/disk.iso"].type, "ftp");
  assert.equal(by["https://drive.google.com/file/d/abc/view"].type, "sharing");
  assert.equal(by["https://www.dropbox.com/s/xyz/f.bin?dl=0"].type, "sharing");
  assert.equal(by["https://site.example/pkg/tool.AppImage"].type, "file");
  assert.equal(by["https://site.example/v/clip.mp4"].type, "video");
  assert.equal(by["https://site.example/a/song.mp3"].type, "audio");
  assert.equal(by["https://site.example/v/stream"].type, "video"); // media element, no extension
  const magnet = out.items.find((i) => i.type === "magnet");
  assert.equal(magnet.name, "Cool Thing");
  assert.equal(magnet.host, "magnet");
  // not downloads / unsafe schemes
  assert.ok(!by["https://site.example/about.html"]);
  assert.ok(!out.items.some((i) => /^(javascript|mailto|file|blob|data):/.test(i.url)));
});

test("dedupes (fragments ignored), counts skipped blob/data media, resolves relative URLs", () => {
  const out = S.processRaw(collect());
  assert.equal(out.items.filter((i) => i.url.endsWith("/files/app.zip")).length, 1);
  assert.equal(out.skippedBlob, 2);
  assert.ok(out.items.every((i) => /^(https?|ftps?|magnet):/.test(i.url)));
});

test("caps the list and reports truncation", () => {
  const links = Array.from({ length: 450 }, (_, i) => `<a href="/f/${i}.zip">x</a>`).join("");
  const out = S.processRaw(collect(`<body>${links}</body>`));
  assert.equal(out.items.length, S.MAX_ITEMS);
  assert.equal(out.truncated, true);
});

test("hostile raw data is validated, never trusted", () => {
  const out = S.processRaw({
    pageUrl: PAGE,
    items: [
      null,
      { href: 42 },
      { tag: "a", href: "javascript:alert(1)//.zip" },
      { tag: "a", href: "<img src=x onerror=alert(1)>.zip", text: "<b>x</b>" },
      { tag: "a", href: "https://e.example/<script>.zip", text: "<script>alert(1)</script>" },
    ],
    blobOrData: "lots",
  });
  assert.equal(out.skippedBlob, 0);
  for (const i of out.items) assert.match(i.url, /^https:\/\//);
});

test("classify rejects other schemes and plain pages", () => {
  assert.equal(S.classify("https://x.example/page", "a", false), null);
  assert.equal(S.classify("ws://x.example/a.zip", "a", false), null);
  assert.equal(S.classify("https://x.example/a.m3u8", "a", false), "stream");
});

test("builds catch_download params: filename only for plain files, referrer only for web links", () => {
  const pick = (item) => S.buildItemParams(item, PAGE, "UA", L.buildCatchParams);
  assert.deepEqual(pick({ url: "https://s.example/a.zip", name: "a.zip", type: "file" }), {
    url: "https://s.example/a.zip",
    filename: "a.zip",
    referrer: PAGE,
    user_agent: "UA",
  });
  const m = pick({ url: "magnet:?xt=urn:btih:abc", name: "Cool", type: "magnet" });
  assert.equal(m.filename, undefined);
  assert.equal(m.referrer, undefined);
  assert.equal(pick({ url: "ftp://h/x.iso", name: "x.iso", type: "ftp" }).referrer, undefined);
  assert.equal(pick({ url: "https://s.example/v", name: "v", type: "video" }).filename, undefined);
});

test("sendSequential sends in order, pauses between items and reports each result", async () => {
  const sent = [];
  const sleeps = [];
  const progress = [];
  const items = [{ url: "a" }, { url: "b" }, { url: "c" }];
  const results = await S.sendSequential(
    items,
    async (i) => {
      sent.push(i.url);
      return i.url === "b" ? { ok: false, message: "boom" } : { ok: true };
    },
    {
      delayMs: 5,
      sleep: async (ms) => sleeps.push(ms),
      onResult: (i, r) => progress.push([i, r.ok]),
    }
  );
  assert.deepEqual(sent, ["a", "b", "c"]);
  assert.deepEqual(sleeps, [5, 5]);
  assert.deepEqual(
    results.map((r) => [r.ok, r.message]),
    [
      [true, ""],
      [false, "boom"],
      [true, ""],
    ]
  );
  assert.deepEqual(progress, [
    [0, true],
    [1, false],
    [2, true],
  ]);
});

test("sendSequential stops when Bystro is unreachable or unpaired and a throw counts as failure", async () => {
  let calls = 0;
  const r = await S.sendSequential(
    [{ url: "a" }, { url: "b" }, { url: "c" }],
    async () => {
      calls++;
      return { ok: false, state: "unreachable", message: "Is Bystro running?" };
    },
    { delayMs: 0 }
  );
  assert.equal(calls, 1);
  assert.equal(r.length, 3);
  assert.ok(r.every((x) => !x.ok && x.message === "Is Bystro running?"));
  const t = await S.sendSequential(
    [{ url: "a" }],
    async () => {
      throw new Error("x");
    },
    { delayMs: 0 }
  );
  assert.deepEqual([t[0].ok, t[0].message], [false, "x"]);
});

test("isSendableUrl accepts web, ftp and magnet only", () => {
  for (const u of [
    "https://a.b/c",
    "http://a.b",
    "ftp://a/b",
    "ftps://a/b",
    "magnet:?xt=urn:btih:1",
  ])
    assert.ok(L.isSendableUrl(u), u);
  for (const u of [
    "file:///x",
    "blob:https://a/1",
    "data:text/plain,x",
    "javascript:1",
    "about:blank",
    "nope",
  ])
    assert.ok(!L.isSendableUrl(u), u);
});
