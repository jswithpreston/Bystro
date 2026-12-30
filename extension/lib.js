// Bystro extension: pure helpers shared by the background worker, popup and options page.
// No browser APIs are touched here, so everything is unit-testable under Node
// (see test/lib.test.mjs). Loaded as a classic script (importScripts / <script>) in the
// browser, where it exposes `BystroLib`, and via require() under Node.
(function (root) {
  "use strict";

  const RPC_URL = "http://127.0.0.1:18442";
  const MAX_DISABLED_DOMAINS = 200; // keeps chrome.storage.sync well inside its quota
  const DOMAIN_RE = /^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)*$/;

  const DEFAULT_SETTINGS = Object.freeze({
    disabledDomains: [],
    autoIntercept: true,
    minFileSize: 0, // 0 = intercept every file
    confirmMode: "browser", // "browser" popup | "app" (inside Bystro) | "off"
    sendCookies: false, // opt-in: needs the optional all-sites permission
    detectMedia: false, // opt-in: list videos seen on a page and show a Download button on them
    autoLaunch: true, // start Bystro (via a bystro:// link) when a send finds it not running
  });

  const CONFIRM_MODES = ["browser", "app", "off"];

  function isDomain(d) {
    return typeof d === "string" && d.length <= 253 && DOMAIN_RE.test(d);
  }

  // Turn whatever is in storage into a complete, well-typed settings object.
  function normalizeSettings(stored) {
    const s = stored || {};
    const min = Number(s.minFileSize);
    return {
      disabledDomains: Array.isArray(s.disabledDomains)
        ? s.disabledDomains.filter(isDomain).slice(0, MAX_DISABLED_DOMAINS)
        : [],
      autoIntercept: s.autoIntercept !== false,
      // `??`-style: a stored 0 is a real choice ("all files"), not "unset".
      minFileSize: Number.isFinite(min) && min >= 0 ? min : DEFAULT_SETTINGS.minFileSize,
      confirmMode: CONFIRM_MODES.includes(s.confirmMode)
        ? s.confirmMode
        : s.confirmMode === undefined && s.askBeforeDownload === false
          ? "off"
          : "browser",
      sendCookies: s.sendCookies === true,
      detectMedia: s.detectMedia === true,
      autoLaunch: s.autoLaunch !== false,
    };
  }

  // Messages and pages may only change known keys with valid values.
  function sanitizeSettingsUpdate(update) {
    const out = {};
    if (!update || typeof update !== "object") return out;
    if (Array.isArray(update.disabledDomains)) {
      out.disabledDomains = Array.from(
        new Set(update.disabledDomains.map((d) => String(d).trim().toLowerCase()).filter(isDomain))
      ).slice(0, MAX_DISABLED_DOMAINS);
    }
    if (typeof update.autoIntercept === "boolean") out.autoIntercept = update.autoIntercept;
    if (CONFIRM_MODES.includes(update.confirmMode)) out.confirmMode = update.confirmMode;
    if (typeof update.sendCookies === "boolean") out.sendCookies = update.sendCookies;
    if (typeof update.detectMedia === "boolean") out.detectMedia = update.detectMedia;
    if (typeof update.autoLaunch === "boolean") out.autoLaunch = update.autoLaunch;
    const min = Number(update.minFileSize);
    if (update.minFileSize !== undefined && Number.isFinite(min) && min >= 0) {
      out.minFileSize = Math.floor(min);
    }
    return out;
  }

  // Only plain web downloads can be accelerated; blob:, data:, file:, ftp: stay in the browser.
  function isInterceptableUrl(url) {
    try {
      const u = new URL(url);
      return u.protocol === "http:" || u.protocol === "https:";
    } catch (e) {
      return false;
    }
  }

  // Everything the daemon's `catch_download` accepts that a user may send on purpose: web files,
  // FTP(S) and magnet links. Used by the page-download features, NOT by auto-interception.
  function isSendableUrl(url) {
    try {
      return ["http:", "https:", "ftp:", "ftps:", "magnet:"].includes(new URL(url).protocol);
    } catch (e) {
      return false;
    }
  }

  function isDomainDisabled(url, disabledDomains) {
    try {
      const host = new URL(url).hostname.toLowerCase();
      return (disabledDomains || []).some((d) => host === d || host.endsWith("." + d));
    } catch (e) {
      return false;
    }
  }

  // `/home/u/file.zip` or `C:\Users\u\file.zip` -> `file.zip`
  function fileNameFromPath(p) {
    if (typeof p !== "string") return "";
    const parts = p.split(/[\\/]/);
    return parts[parts.length - 1] || "";
  }

  // Decide whether a browser download should be handed to Bystro.
  function interceptDecision(item, settings) {
    if (!item || (item.state && item.state !== "in_progress"))
      return { intercept: false, reason: "not in progress" };
    const url = item.finalUrl || item.url;
    if (!isInterceptableUrl(url)) return { intercept: false, reason: "unsupported scheme" };
    if (!settings.autoIntercept) return { intercept: false, reason: "auto-intercept off" };
    // Chrome reports -1 (or 0) when the size is unknown; unknown sizes are intercepted.
    const size = item.totalBytes > 0 ? item.totalBytes : item.fileSize > 0 ? item.fileSize : 0;
    if (size > 0 && size < settings.minFileSize)
      return { intercept: false, reason: "below minimum size" };
    if (isDomainDisabled(url, settings.disabledDomains))
      return { intercept: false, reason: "domain disabled" };
    return { intercept: true, reason: "" };
  }

  // Parameters for the daemon's `catch_download`. The size is deliberately NOT sent: the
  // engine reads the real size from the server. Empty values are omitted.
  function buildCatchParams(o) {
    const p = { url: o.url };
    if (o.filename) p.filename = o.filename;
    if (o.referrer) p.referrer = o.referrer;
    if (o.cookies) p.cookies = o.cookies;
    if (o.userAgent) p.user_agent = o.userAgent;
    if (o.confirm === true || o.confirm === "app") p.confirm = "app";
    else if (o.confirm === "browser") p.confirm = "browser";
    return p;
  }

  // One authenticated JSON-RPC call. Never throws; resolves to
  // { state: 'ok' | 'unauthorized' | 'unreachable' | 'error', result?, message? }.
  async function rpc(method, params, token, fetchImpl) {
    const doFetch = fetchImpl || (typeof fetch === "function" ? fetch : null);
    const headers = { "Content-Type": "application/json" };
    if (token) headers.Authorization = "Bearer " + token;
    let res;
    try {
      res = await doFetch(RPC_URL, {
        method: "POST",
        headers,
        body: JSON.stringify({ jsonrpc: "2.0", method, params: params || {}, id: Date.now() }),
      });
    } catch (e) {
      return { state: "unreachable", message: "Bystro is not running" };
    }
    if (res.status === 401) return { state: "unauthorized", message: "Not paired with Bystro" };
    let data = null;
    try {
      data = await res.json();
    } catch (e) {
      /* fall through */
    }
    if (!res.ok) {
      return {
        state: "error",
        message: (data && data.error && (data.error.message || data.error)) || "HTTP " + res.status,
      };
    }
    if (data && data.error) return { state: "error", message: data.error.message || "RPC error" };
    return { state: "ok", result: data ? data.result : undefined };
  }

  // ---- media detection -------------------------------------------------------------------
  // The background worker watches response headers (never bodies) for video and audio files and
  // streaming playlists, so the popup can list them. These helpers decide what counts.

  const MIN_MEDIA_BYTES = 500 * 1024; // smaller responses are previews, ads and fragments
  const MAX_MEDIA_PER_TAB = 20;
  const MEDIA_EXT =
    /\.(mp4|m4v|webm|mkv|mov|avi|flv|wmv|mpe?g|mp3|m4a|ogg|oga|ogv|opus|wav|flac)$/i;
  const PLAYLIST_EXT = /\.(m3u8|mpd)$/i;
  // Pieces of an adaptive stream: useless on their own.
  const SEGMENT_EXT = /\.(ts|m4s|m4f|cmfv|cmfa|vtt|webvtt)$/i;
  const SEGMENT_TYPES = new Set(["video/mp2t", "video/iso.segment", "audio/iso.segment"]);
  const PLAYLIST_TYPES = new Set([
    "application/vnd.apple.mpegurl",
    "application/x-mpegurl",
    "audio/mpegurl",
    "audio/x-mpegurl",
    "application/dash+xml",
  ]);
  const GENERIC_TYPES = new Set(["", "application/octet-stream", "binary/octet-stream"]);

  function nameFromMediaUrl(u, contentDisposition) {
    const cd = /filename\*?=(?:UTF-8'')?"?([^";]+)"?/i.exec(contentDisposition || "");
    let name = "";
    try {
      name = cd ? decodeURIComponent(cd[1]) : decodeURIComponent(u.pathname.split("/").pop() || "");
    } catch (e) {
      name = (cd ? cd[1] : u.pathname.split("/").pop()) || "";
    }
    return (name || u.hostname).slice(0, 120);
  }

  // `d`: { url, method, statusCode, contentType, contentLength, contentRange,
  // contentDisposition } for one response. Returns null for anything that is not a media file or
  // playlist worth offering, else { url, kind: "file" | "playlist", type, size, name }.
  function classifyMedia(d, minBytes) {
    if (!d || !isInterceptableUrl(d.url)) return null;
    if (d.method && String(d.method).toUpperCase() !== "GET") return null;
    if (d.statusCode !== 200 && d.statusCode !== 206) return null;
    const u = new URL(d.url);
    const path = u.pathname;
    const type = String(d.contentType || "")
      .split(";")[0]
      .trim()
      .toLowerCase();
    // YouTube serves adaptive pieces from googlevideo.com; the page address (yt-dlp) is the
    // way to download those, so they are never listed.
    if (/(^|\.)googlevideo\.com$/.test(u.hostname)) return null;
    if (SEGMENT_EXT.test(path) || SEGMENT_TYPES.has(type)) return null;

    const name = nameFromMediaUrl(u, d.contentDisposition);
    if (PLAYLIST_EXT.test(path) || PLAYLIST_TYPES.has(type)) {
      return { url: d.url, kind: "playlist", type: type || "playlist", size: 0, name };
    }

    const extMedia = MEDIA_EXT.test(path);
    const typeMedia = type.startsWith("video/") || type.startsWith("audio/");
    if (!(typeMedia || (GENERIC_TYPES.has(type) && extMedia))) return null;

    let size = 0;
    const range = /\/(\d+)\s*$/.exec(String(d.contentRange || ""));
    if (d.statusCode === 206 && range) size = Number(range[1]);
    else if (Number(d.contentLength) > 0) size = Number(d.contentLength);
    const min = minBytes === undefined ? MIN_MEDIA_BYTES : minBytes;
    // A response of unknown length is only believable when the address itself says "media".
    if (size === 0 ? !extMedia : size < min) return null;
    return { url: d.url, kind: "file", type: type || "media", size, name };
  }

  // Newest first, one entry per address (a player re-requests the same file with Range headers),
  // capped so a long session cannot grow without bound.
  function addMedia(list, item) {
    const key = (x) => x.url.split("#")[0];
    const rest = (list || []).filter((x) => key(x) !== key(item));
    return [item, ...rest].slice(0, MAX_MEDIA_PER_TAB);
  }

  // What the page's own Download button should send for a <video>. A plain media file address is
  // fetched directly; blob: streams and signed or extension-less CDN links are handed over as the
  // page address instead, so yt-dlp (which knows the site) does the work.
  function chooseVideoTarget(mediaUrl, pageUrl) {
    if (isInterceptableUrl(mediaUrl) && MEDIA_EXT.test(new URL(mediaUrl).pathname)) {
      return { url: mediaUrl, viaPage: false };
    }
    return isSendableUrl(pageUrl) ? { url: pageUrl, viaPage: true } : null;
  }

  // Make sure the Bystro app is up. Dependency-injected so it is testable without a browser:
  // ping() -> { state }, launch() starts the app, sleep(ms) waits, now() -> ms.
  // "unauthorized" counts as up (the app answers; pairing is a separate problem).
  async function ensureBystroRunning(deps) {
    const { ping, launch, sleep, now, timeoutMs = 25000, pollMs = 600 } = deps;
    const isUp = async () => {
      const r = await ping();
      return !!r && (r.state === "ok" || r.state === "unauthorized");
    };
    if (await isUp()) return { ok: true, launched: false };
    const start = now();
    await launch();
    while (now() - start < timeoutMs) {
      await sleep(pollMs);
      if (await isUp()) return { ok: true, launched: true };
    }
    return { ok: false, launched: true, reason: "timeout" };
  }

  const api = {
    ensureBystroRunning,
    RPC_URL,
    MAX_DISABLED_DOMAINS,
    DEFAULT_SETTINGS,
    isDomain,
    normalizeSettings,
    sanitizeSettingsUpdate,
    isInterceptableUrl,
    isSendableUrl,
    isDomainDisabled,
    fileNameFromPath,
    interceptDecision,
    buildCatchParams,
    rpc,
    MIN_MEDIA_BYTES,
    MAX_MEDIA_PER_TAB,
    classifyMedia,
    addMedia,
    chooseVideoTarget,
  };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else root.BystroLib = api;
})(typeof self !== "undefined" ? self : this);
