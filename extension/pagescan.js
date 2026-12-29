// Bystro extension: finding downloads on a page. Pure logic, no browser APIs except inside
// `collectRaw`, which is the ONE function injected into the page (on demand, after the user clicks
// "Find downloads" in the popup). Everything it returns is untrusted page data: `processRaw`
// validates and normalises it, and the UI must render it with textContent only.
// Loaded as a classic script in the browser (exposes `BystroScan`) and via require() in Node tests.
(function (root) {
  "use strict";

  const MAX_ITEMS = 200; // what the popup lists
  const MAX_RAW = 3000; // how many DOM candidates the injected collector returns at most
  const SEND_DELAY_MS = 150; // pause between two items sent to the daemon
  const SCHEMES = ["http:", "https:", "ftp:", "ftps:", "magnet:"];

  // Extensions that are worth offering as a download when they are the target of a link.
  const FILE_EXTENSIONS = new Set(
    (
      "zip 7z rar tar gz tgz bz2 tbz2 xz txz zst lz lzma cab iso img dmg pkg exe msi deb rpm appimage " +
      "apk flatpak snap jar whl bin run sh " +
      "pdf epub mobi djvu doc docx xls xlsx ppt pptx odt ods odp csv " +
      "mp4 m4v mkv webm avi mov wmv flv mpg mpeg ogv 3gp " +
      "mp3 flac wav ogg oga opus m4a aac wma aiff " +
      "torrent m3u8 mpd"
    ).split(" ")
  );
  const STREAM_EXTENSIONS = new Set(["m3u8", "mpd"]);
  const VIDEO_EXTENSIONS = new Set("mp4 m4v mkv webm avi mov wmv flv mpg mpeg ogv 3gp".split(" "));
  const AUDIO_EXTENSIONS = new Set("mp3 flac wav ogg oga opus m4a aac wma aiff".split(" "));
  const SHARING_HOSTS = [
    "drive.google.com",
    "docs.google.com",
    "dropbox.com",
    "mediafire.com",
    "mega.nz",
    "mega.co.nz",
    "1drv.ms",
    "onedrive.live.com",
  ];

  function isSupportedScheme(url) {
    try {
      return SCHEMES.includes(new URL(url).protocol);
    } catch (e) {
      return false;
    }
  }

  // The injected collector. SELF-CONTAINED on purpose: it is serialised and run inside the page by
  // scripting.executeScript({ func }), so it cannot reference anything outside its own body. It only
  // reads attributes (never evaluates page script, never follows links) and caps what it returns.
  function collectRaw() {
    const out = [];
    let blobOrData = 0;
    const add = (tag, href, text, download) => {
      if (typeof href !== "string" || !href) return;
      if (/^(blob|data):/i.test(href)) {
        blobOrData++;
        return;
      }
      if (out.length < 3000) {
        out.push({
          tag,
          href: href.slice(0, 4096),
          text: String(text || "").slice(0, 200),
          download: !!download,
        });
      }
    };
    for (const a of document.querySelectorAll("a[href], area[href]")) {
      add("a", a.href, a.textContent || a.getAttribute("title"), a.hasAttribute("download"));
    }
    for (const m of document.querySelectorAll("video, audio, source")) {
      const parent = m.tagName === "SOURCE" ? m.parentElement : m;
      const kind = parent && parent.tagName === "AUDIO" ? "audio" : "video";
      const src = m.tagName === "SOURCE" ? m.src : m.currentSrc || m.src;
      add(kind, src, m.getAttribute("title") || "", false);
    }
    return { items: out, blobOrData, pageUrl: location.href, pageTitle: document.title };
  }

  function lastExtension(pathname) {
    const name = pathname.split("/").pop() || "";
    const dot = name.lastIndexOf(".");
    return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
  }

  function safeDecode(s) {
    try {
      return decodeURIComponent(s);
    } catch (e) {
      return s;
    }
  }

  function isSharingHost(host) {
    return SHARING_HOSTS.some((h) => host === h || host.endsWith("." + h));
  }

  // Type badge for a (valid, supported) URL, or null when it is not a download candidate.
  // `hint` is "a", "video" or "audio": media elements are always candidates.
  function classify(url, hint, hasDownloadAttr) {
    let u;
    try {
      u = new URL(url);
    } catch (e) {
      return null;
    }
    if (!SCHEMES.includes(u.protocol)) return null;
    if (u.protocol === "magnet:") return "magnet";
    if (u.protocol === "ftp:" || u.protocol === "ftps:") return "ftp";
    const ext = lastExtension(u.pathname);
    if (ext === "torrent") return "torrent";
    if (isSharingHost(u.hostname.toLowerCase())) return "sharing";
    if (STREAM_EXTENSIONS.has(ext)) return "stream";
    if (hint === "video" || hint === "audio") return hint;
    if (VIDEO_EXTENSIONS.has(ext)) return "video";
    if (AUDIO_EXTENSIONS.has(ext)) return "audio";
    if (FILE_EXTENSIONS.has(ext) || hasDownloadAttr) return "file";
    return null;
  }

  function displayName(u, text) {
    if (u.protocol === "magnet:") {
      const dn = u.searchParams.get("dn");
      if (dn) return dn.slice(0, 120);
      const m = /xt=urn:btih:([0-9a-z]+)/i.exec(u.search);
      return m ? "magnet " + m[1].slice(0, 12) : "magnet link";
    }
    const base = safeDecode(u.pathname.split("/").filter(Boolean).pop() || "");
    if (base) return base.slice(0, 120);
    const t = String(text || "")
      .replace(/\s+/g, " ")
      .trim();
    return (t || u.hostname).slice(0, 120);
  }

  // raw = what collectRaw returned (untrusted). Returns the candidates to show.
  function processRaw(raw, opts) {
    const max = (opts && opts.max) || MAX_ITEMS;
    const items = [];
    const seen = new Set();
    let skippedBlob = raw && Number.isFinite(raw.blobOrData) ? raw.blobOrData : 0;
    let skippedOther = 0;
    let truncated = false;
    const list = raw && Array.isArray(raw.items) ? raw.items.slice(0, MAX_RAW) : [];
    for (const r of list) {
      if (!r || typeof r.href !== "string") continue;
      let u;
      try {
        // Relative URLs are already absolute (a.href), but resolve against the page to be safe.
        u = new URL(r.href, raw.pageUrl);
      } catch (e) {
        skippedOther++;
        continue;
      }
      if (u.protocol === "blob:" || u.protocol === "data:") {
        skippedBlob++;
        continue;
      }
      if (!SCHEMES.includes(u.protocol)) {
        skippedOther++;
        continue;
      }
      if (u.protocol !== "magnet:") u.hash = "";
      const type = classify(u.href, r.tag, r.download === true);
      if (!type) continue;
      const url = u.href;
      if (seen.has(url)) continue;
      seen.add(url);
      if (items.length >= max) {
        truncated = true;
        continue;
      }
      items.push({
        url,
        name: displayName(u, r.text),
        host: u.protocol === "magnet:" ? "magnet" : u.hostname,
        type,
      });
    }
    return { items, skippedBlob, skippedOther, truncated };
  }

  // The daemon names magnet/ftp/sharing links itself; only plain files get our name hint, and
  // only when it looks like a file name (has an extension).
  function filenameHint(item) {
    const plain = item.type === "file" || item.type === "video" || item.type === "audio";
    const name = typeof item.name === "string" ? item.name : "";
    return plain && /\.[A-Za-z0-9]{1,8}$/.test(name) ? name : "";
  }

  // catch_download params for one item; `pageUrl` is sent as the referrer (http/https only).
  function buildItemParams(item, pageUrl, userAgent, buildCatchParams) {
    const isWeb = /^https?:/i.test(item.url);
    return buildCatchParams({
      url: item.url,
      filename: filenameHint(item),
      referrer: isWeb && /^https?:/i.test(pageUrl || "") ? pageUrl : "",
      userAgent,
    });
  }

  // Send items one after another with a small pause. `send(item)` resolves to
  // { ok: true } or { ok: false, message }; it must not throw (a throw is reported as failed).
  async function sendSequential(items, send, opts) {
    const delay = opts && opts.delayMs !== undefined ? opts.delayMs : SEND_DELAY_MS;
    const sleep = (opts && opts.sleep) || ((ms) => new Promise((r) => setTimeout(r, ms)));
    const onResult = (opts && opts.onResult) || (() => {});
    const results = [];
    for (let i = 0; i < items.length; i++) {
      let r;
      try {
        r = await send(items[i]);
      } catch (e) {
        r = { ok: false, message: String((e && e.message) || e) };
      }
      const res = { url: items[i].url, ok: !!(r && r.ok), message: (r && r.message) || "" };
      results.push(res);
      onResult(i, res);
      // A dead or unpaired daemon will not recover mid-batch: stop instead of failing N times.
      if (!res.ok && r && (r.state === "unreachable" || r.state === "unauthorized")) {
        for (let j = i + 1; j < items.length; j++) {
          const skipped = { url: items[j].url, ok: false, message: res.message };
          results.push(skipped);
          onResult(j, skipped);
        }
        break;
      }
      if (i < items.length - 1 && delay > 0) await sleep(delay);
    }
    return results;
  }

  const api = {
    MAX_ITEMS,
    MAX_RAW,
    SEND_DELAY_MS,
    SCHEMES,
    FILE_EXTENSIONS,
    isSupportedScheme,
    collectRaw,
    classify,
    processRaw,
    filenameHint,
    buildItemParams,
    sendSequential,
  };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else root.BystroScan = api;
})(typeof self !== "undefined" ? self : this);
