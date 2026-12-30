import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { JSDOM } from "jsdom";

const require = createRequire(import.meta.url);
const L = require("../lib.js");

const base = { method: "GET", statusCode: 200, contentLength: "5000000" };
const media = (o) => L.classifyMedia({ ...base, ...o });

test("a video file with a media content type is listed with its size and name", () => {
  const m = media({ url: "https://cdn.example/v/clip.mp4?token=1", contentType: "video/mp4" });
  assert.deepEqual(m, {
    url: "https://cdn.example/v/clip.mp4?token=1",
    kind: "file",
    type: "video/mp4",
    size: 5000000,
    name: "clip.mp4",
  });
});

test("the size of a ranged (206) response is the whole file, not the slice", () => {
  const m = media({
    url: "https://cdn.example/a.webm",
    statusCode: 206,
    contentType: "video/webm",
    contentLength: "65536",
    contentRange: "bytes 0-65535/48000000",
  });
  assert.equal(m.size, 48000000);
});

test("HLS and DASH playlists are listed as streams, whatever their size", () => {
  const hls = media({ url: "https://x.example/live/master.m3u8", contentLength: "400" });
  assert.equal(hls.kind, "playlist");
  const dash = media({
    url: "https://x.example/stream?id=1",
    contentType: "application/dash+xml",
    contentLength: "900",
  });
  assert.equal(dash.kind, "playlist");
});

test("stream fragments, tiny clips, images and pages are ignored", () => {
  assert.equal(media({ url: "https://x.example/seg1.ts", contentType: "video/mp2t" }), null);
  assert.equal(media({ url: "https://x.example/a.m4s", contentType: "video/mp4" }), null);
  assert.equal(
    media({ url: "https://x.example/ad.mp4", contentType: "video/mp4", contentLength: "9000" }),
    null
  );
  assert.equal(media({ url: "https://x.example/p.jpg", contentType: "image/jpeg" }), null);
  assert.equal(media({ url: "https://x.example/", contentType: "text/html" }), null);
});

test("YouTube's adaptive pieces are never listed (the page address is the way)", () => {
  assert.equal(
    media({ url: "https://rr1---sn.googlevideo.com/videoplayback?x=1", contentType: "video/mp4" }),
    null
  );
});

test("only successful GET responses count", () => {
  const u = "https://x.example/a.mp4";
  assert.equal(media({ url: u, contentType: "video/mp4", statusCode: 404 }), null);
  assert.equal(media({ url: u, contentType: "video/mp4", method: "POST" }), null);
  assert.equal(media({ url: "ftp://x.example/a.mp4", contentType: "video/mp4" }), null);
  assert.equal(media({ url: "not a url", contentType: "video/mp4" }), null);
});

test("a generic content type counts only when the address says it is media", () => {
  const generic = { contentType: "application/octet-stream" };
  assert.equal(media({ url: "https://x.example/movie.mkv", ...generic }).kind, "file");
  assert.equal(media({ url: "https://x.example/blob?id=3", ...generic }), null);
});

test("an unknown length is accepted only for an address that names a media file", () => {
  const unknown = { contentLength: undefined, contentType: "video/mp4" };
  assert.equal(media({ url: "https://x.example/live.mp4", ...unknown }).size, 0);
  assert.equal(media({ url: "https://x.example/stream?id=2", ...unknown }), null);
});

test("Content-Disposition names the file", () => {
  const m = media({
    url: "https://x.example/get?id=9",
    contentType: "video/mp4",
    contentDisposition: 'attachment; filename="Holiday 2026.mp4"',
  });
  assert.equal(m.name, "Holiday 2026.mp4");
});

test("addMedia keeps one entry per address, newest first, capped", () => {
  const item = (n) => ({ url: `https://x.example/${n}.mp4`, kind: "file", name: `${n}.mp4` });
  let list = [];
  for (let i = 0; i < 30; i++) list = L.addMedia(list, item(i));
  assert.equal(list.length, L.MAX_MEDIA_PER_TAB);
  assert.equal(list[0].name, "29.mp4");
  list = L.addMedia(list, item(25));
  assert.equal(list[0].name, "25.mp4");
  assert.equal(list.filter((x) => x.name === "25.mp4").length, 1);
});

test("the video button sends plain media files directly and everything else as the page", () => {
  const page = "https://site.example/watch/1";
  assert.deepEqual(L.chooseVideoTarget("https://cdn.example/a/v.mp4?sig=1", page), {
    url: "https://cdn.example/a/v.mp4?sig=1",
    viaPage: false,
  });
  assert.deepEqual(L.chooseVideoTarget("blob:https://site.example/uuid", page), {
    url: page,
    viaPage: true,
  });
  assert.deepEqual(L.chooseVideoTarget("https://v16.cdn.example/video/tos/abc?sig=1", page), {
    url: page,
    viaPage: true,
  });
  assert.equal(L.chooseVideoTarget("blob:x", "about:blank"), null);
});

test("detection is off by default and survives normalisation", () => {
  assert.equal(L.DEFAULT_SETTINGS.detectMedia, false);
  assert.equal(L.normalizeSettings({}).detectMedia, false);
  assert.equal(L.normalizeSettings({ detectMedia: "yes" }).detectMedia, false);
  assert.equal(L.normalizeSettings({ detectMedia: true }).detectMedia, true);
  assert.deepEqual(L.sanitizeSettingsUpdate({ detectMedia: true, evil: 1 }), { detectMedia: true });
});

// ---- the button on the page -----------------------------------------------------------

function overlayPage({ videoSrc, disabledDomains = [], hook } = {}) {
  const dom = new JSDOM(`<!doctype html><body><video id="v"></video></body>`, {
    url: "https://site.example/watch/1",
    runScripts: "outside-only",
  });
  const { window } = dom;
  const sent = [];
  window.BystroLib = L;
  if (hook) window.__bystroOverlayTest = hook;
  window.chrome = {
    storage: { sync: { get: async () => ({ disabledDomains }) } },
    runtime: {
      sendMessage: async (m) => {
        sent.push(m);
        return { ok: true };
      },
    },
  };
  const video = window.document.getElementById("v");
  Object.defineProperty(video, "currentSrc", { value: videoSrc || "" });
  video.getBoundingClientRect = () => ({
    left: 0,
    top: 0,
    right: 640,
    bottom: 360,
    width: 640,
    height: 360,
  });
  window.eval(readFileSync(new URL("../overlay.js", import.meta.url), "utf8"));
  return { window, video, sent };
}

const tick = () => new Promise((r) => setTimeout(r, 20));

test("hovering a big video shows the button, and clicking it asks the worker to download", async () => {
  const hook = {};
  const { window, sent } = overlayPage({
    videoSrc: "blob:https://site.example/abc",
    hook,
  });
  await tick();
  window.document.dispatchEvent(
    new window.MouseEvent("pointermove", { clientX: 100, clientY: 100, bubbles: true })
  );
  assert.ok(hook.button, "the button was created on hover");
  assert.equal(hook.button.style.display, "flex");
  hook.button.dispatchEvent(new window.MouseEvent("click", { bubbles: true }));
  await tick();
  assert.deepEqual(JSON.parse(JSON.stringify(sent)), [
    { type: "videoDownload", mediaUrl: "blob:https://site.example/abc" },
  ]);
  assert.match(hook.label.textContent, /Sent to Bystro/);
});

test("a video that starts playing shows the round button by itself", async () => {
  const hook = {};
  const { window, video } = overlayPage({ hook });
  await tick();
  video.dispatchEvent(new window.Event("play", { bubbles: false }));
  assert.ok(hook.button, "button created on play");
  assert.equal(hook.button.style.display, "flex");
  assert.equal(hook.button.getAttribute("aria-label"), "Download with Bystro");
});

test("the pointer outside every video shows nothing", async () => {
  const hook = {};
  const { window } = overlayPage({ hook });
  await tick();
  window.document.dispatchEvent(
    new window.MouseEvent("pointermove", { clientX: 900, clientY: 900, bubbles: true })
  );
  assert.equal(hook.button, undefined);
});

test("a site on the disabled list gets no overlay at all", async () => {
  const { window } = overlayPage({ disabledDomains: ["site.example"] });
  await tick();
  window.document.dispatchEvent(
    new window.MouseEvent("pointermove", { clientX: 100, clientY: 100, bubbles: true })
  );
  assert.equal(window.document.documentElement.children.length, 2); // head + body only
});
