// Bystro Browser Extension - background worker (service worker in Chrome, event page in
// Firefox). Intercepts browser downloads and hands them to the local Bystro daemon.

if (typeof importScripts === "function") importScripts("lib.js", "pagescan.js"); // Firefox loads them via manifest
const L = self.BystroLib;
const S = self.BystroScan;

const SETTING_KEYS = Object.keys(L.DEFAULT_SETTINGS);
const STATUS_ALARM = "bystro-status";

async function getSettings() {
  return L.normalizeSettings(await chrome.storage.sync.get(SETTING_KEYS));
}

// The pairing token lives in storage.local: it is a secret and must not sync across devices.
async function getToken() {
  const { rpcToken } = await chrome.storage.local.get("rpcToken");
  return typeof rpcToken === "string" ? rpcToken.trim() : "";
}

// Cookies are only gathered when the user opted in and granted the all-sites permission.
async function getCookiesForUrl(url) {
  try {
    const cookies = await chrome.cookies.getAll({ url });
    return cookies.map((c) => `${c.name}=${c.value}`).join("; ");
  } catch (e) {
    return "";
  }
}

function showNotification(title, message) {
  chrome.notifications.create({
    type: "basic",
    iconUrl: "icons/icon-48.png",
    title,
    message,
    priority: 1,
  });
}

// ---- daemon status badge ---------------------------------------------------------------

const BADGES = {
  ok: { text: "", color: "#00d4aa" },
  unauthorized: { text: "!", color: "#e0a800" },
  unreachable: { text: "off", color: "#777777" },
  error: { text: "!", color: "#d9534f" },
};

async function refreshStatus() {
  const r = await L.rpc("ping", {}, await getToken());
  const badge = BADGES[r.state] || BADGES.error;
  try {
    await chrome.action.setBadgeText({ text: badge.text });
    await chrome.action.setBadgeBackgroundColor({ color: badge.color });
  } catch (e) {
    /* badge is cosmetic */
  }
  return r;
}

// ---- sending to Bystro -----------------------------------------------------------------

const LAUNCH_COOLDOWN_MS = 30000;
const LAUNCH_KEY = "bystroLastLaunch";
let lastLaunchMem = 0;
let ensureInFlight = null;

async function getLastLaunch() {
  try {
    const v = (await chrome.storage.session.get(LAUNCH_KEY))[LAUNCH_KEY];
    if (typeof v === "number") return Math.max(v, lastLaunchMem);
  } catch (e) {
    /* storage.session unavailable: use memory */
  }
  return lastLaunchMem;
}

// Opens bystro:// in a background tab so the OS starts the registered handler, then closes it.
async function launchBystro() {
  if (Date.now() - (await getLastLaunch()) < LAUNCH_COOLDOWN_MS) return; // just keep polling
  lastLaunchMem = Date.now();
  try {
    await chrome.storage.session.set({ [LAUNCH_KEY]: lastLaunchMem });
  } catch (e) {
    /* memory fallback */
  }
  try {
    const tab = await chrome.tabs.create({ url: "bystro://wake", active: false });
    setTimeout(() => {
      try {
        Promise.resolve(chrome.tabs.remove(tab.id)).catch(() => {});
      } catch (e) {
        /* tab already gone */
      }
    }, 3000);
  } catch (e) {
    /* no handler or tabs blocked: the wait below will time out */
  }
}

// Concurrent sends share one start-and-wait.
function ensureBystro() {
  if (!ensureInFlight) {
    ensureInFlight = (async () => {
      const token = await getToken();
      return L.ensureBystroRunning({
        ping: () => L.rpc("ping", {}, token),
        launch: launchBystro,
        sleep: (ms) => new Promise((r) => setTimeout(r, ms)),
        now: () => Date.now(),
      });
    })().finally(() => {
      ensureInFlight = null;
    });
  }
  return ensureInFlight;
}

// Throws an Error whose `.state` is the failing RPC state.
async function sendToBystro({ url, filename, referrer, confirm }) {
  const settings = await getSettings();
  const params = L.buildCatchParams({
    url,
    filename,
    referrer,
    cookies: settings.sendCookies && L.isInterceptableUrl(url) ? await getCookiesForUrl(url) : "",
    userAgent: navigator.userAgent,
    confirm,
  });
  let r = await L.rpc("catch_download", params, await getToken());
  if (r.state === "unreachable" && settings.autoLaunch) {
    const up = await ensureBystro();
    if (up.ok) r = await L.rpc("catch_download", params, await getToken());
  }
  if (r.state !== "ok") {
    const err = new Error(r.message || "Bystro rejected the download");
    err.state = r.state;
    throw err;
  }
  return r.result;
}

function failureMessage(err) {
  if (err.state === "unauthorized")
    return "Bystro is running but this extension is not paired. Open the extension settings and paste the pairing token.";
  if (err.state === "unreachable") return "Is Bystro running?";
  return err.message || "Unknown error";
}

// ---- download interception -------------------------------------------------------------

chrome.downloads.onCreated.addListener(async (item) => {
  const settings = await getSettings();
  if (!L.interceptDecision(item, settings).intercept) return;

  // Stop the browser's copy first so bytes aren't written twice.
  try {
    await chrome.downloads.pause(item.id);
  } catch (e) {
    return; // already finished or gone
  }

  let result;
  try {
    result = await sendToBystro({
      // finalUrl is the post-redirect URL; the filename is often not decided yet at this
      // point, so when it's empty Bystro takes the name from the response headers.
      url: item.finalUrl || item.url,
      filename: L.fileNameFromPath(item.filename),
      referrer: item.referrer,
      confirm: settings.confirmMode === "off" ? undefined : settings.confirmMode,
    });
  } catch (err) {
    console.warn("Bystro could not take the download:", err.message);
    try {
      await chrome.downloads.resume(item.id);
    } catch (e) {
      /* ignore */
    }
    showNotification(
      "Bystro unavailable - using the browser",
      err.state === "unreachable" && settings.autoLaunch
        ? "Bystro could not be started, so the browser is downloading this itself."
        : failureMessage(err)
    );
    refreshStatus();
    return;
  }

  // Bystro owns it now: drop the browser's partial file and its download-shelf entry.
  try {
    await chrome.downloads.cancel(item.id);
  } catch (e) {
    /* already cancelled */
  }
  try {
    await chrome.downloads.removeFile(item.id);
  } catch (e) {
    /* no file was written yet */
  }
  try {
    await chrome.downloads.erase({ id: item.id });
  } catch (e) {
    /* ignore */
  }
  // "browser": the confirm popup is the feedback; "app": the Bystro window is; "off": notify.
  let shown = settings.confirmMode === "app";
  if (settings.confirmMode === "browser" && result && result.download_id) {
    shown = await openConfirmWindow(result.download_id);
  }
  if (!shown) {
    showNotification(
      "Bystro download started",
      `${L.fileNameFromPath(item.filename) || "File"} sent to Bystro`
    );
  }
});

// ---- confirm popup (IDM style) ---------------------------------------------------------

const MAX_CONFIRM_WINDOWS = 4;
const confirmWindows = new Set();
const CONFIRM_W = 500;
const CONFIRM_H = 360;

chrome.windows.onRemoved.addListener((id) => confirmWindows.delete(id));

// Resolves true when a popup is showing (or deliberately skipped because too many are open),
// false when it could not be opened. Never throws: the interception must not depend on it.
async function openConfirmWindow(downloadId) {
  if (confirmWindows.size >= MAX_CONFIRM_WINDOWS) return true; // the download just continues
  try {
    const opts = {
      url: chrome.runtime.getURL("confirm.html?id=" + encodeURIComponent(downloadId)),
      type: "popup",
      width: CONFIRM_W,
      height: CONFIRM_H,
      focused: true,
    };
    try {
      const w = await chrome.windows.getLastFocused();
      if (w && Number.isFinite(w.left) && Number.isFinite(w.top)) {
        opts.left = Math.max(0, Math.round(w.left + ((w.width || CONFIRM_W) - CONFIRM_W) / 2));
        opts.top = Math.max(0, Math.round(w.top + ((w.height || CONFIRM_H) - CONFIRM_H) / 2));
      }
    } catch (e) {
      /* no focused window: let the browser place it */
    }
    const win = await chrome.windows.create(opts);
    if (win && win.id !== undefined) confirmWindows.add(win.id);
    return true;
  } catch (e) {
    console.warn("Could not open the confirm window:", e && e.message);
    return false;
  }
}

// ---- media detection (opt-in) ----------------------------------------------------------
// With "Detect videos" on and the all-sites permission granted, the worker watches response
// HEADERS (never bodies) for video, audio and streaming playlists, keeps a short per-tab list in
// session storage (gone when the browser closes) and shows the count on the toolbar icon. The
// popup lists them. Nothing leaves the browser until the user clicks Download.

const OVERLAY_ID = "bystro-video-button";
const ALL_SITES = { origins: ["<all_urls>"] };
const mediaMemory = new Map(); // fallback when storage.session is unavailable
const hasSessionStore = !!(chrome.storage && chrome.storage.session);
let mediaChain = Promise.resolve();

function withMediaLock(fn) {
  mediaChain = mediaChain.then(fn, fn);
  return mediaChain;
}

async function loadMedia(tabId) {
  if (!hasSessionStore) return mediaMemory.get(tabId) || [];
  const key = "media:" + tabId;
  const o = await chrome.storage.session.get(key);
  return Array.isArray(o[key]) ? o[key] : [];
}

async function saveMedia(tabId, list) {
  if (!hasSessionStore) {
    if (list.length) mediaMemory.set(tabId, list);
    else mediaMemory.delete(tabId);
  } else if (list.length) {
    await chrome.storage.session.set({ ["media:" + tabId]: list });
  } else {
    await chrome.storage.session.remove("media:" + tabId);
  }
  try {
    // null removes the per-tab override, so the daemon status badge shows again.
    await chrome.action.setBadgeText({ tabId, text: list.length ? String(list.length) : null });
    if (list.length) await chrome.action.setBadgeBackgroundColor({ tabId, color: "#00d4aa" });
  } catch (e) {
    /* the tab is gone, or the badge is cosmetic */
  }
}

function headerValue(headers, name) {
  const h = (headers || []).find((x) => x.name && x.name.toLowerCase() === name);
  return h && typeof h.value === "string" ? h.value : "";
}

function onMediaResponse(d) {
  if (d.tabId < 0) return;
  const item = L.classifyMedia({
    url: d.url,
    method: d.method,
    statusCode: d.statusCode,
    contentType: headerValue(d.responseHeaders, "content-type"),
    contentLength: headerValue(d.responseHeaders, "content-length"),
    contentRange: headerValue(d.responseHeaders, "content-range"),
    contentDisposition: headerValue(d.responseHeaders, "content-disposition"),
  });
  if (!item) return;
  withMediaLock(async () => {
    if (!(await getSettings()).detectMedia) return;
    await saveMedia(d.tabId, L.addMedia(await loadMedia(d.tabId), item));
  }).catch(() => {});
}

if (chrome.webRequest && chrome.webRequest.onHeadersReceived) {
  // Listeners only ever fire for sites the user granted access to.
  chrome.webRequest.onHeadersReceived.addListener(
    onMediaResponse,
    { urls: ["http://*/*", "https://*/*"], types: ["media", "xmlhttprequest", "other"] },
    ["responseHeaders"]
  );
}

chrome.tabs.onUpdated.addListener((tabId, changeInfo) => {
  // A new page replaces the old list; same-page updates (title, favicon) do not.
  if (changeInfo.status === "loading" && changeInfo.url) {
    withMediaLock(() => saveMedia(tabId, [])).catch(() => {});
  }
});
chrome.tabs.onRemoved.addListener((tabId) => {
  withMediaLock(() => saveMedia(tabId, [])).catch(() => {});
});

// The Download button on videos is a content script that exists only while the feature is on AND
// the all-sites permission is granted; turning either off unregisters it.
async function syncDetection() {
  try {
    const wanted =
      (await getSettings()).detectMedia && (await chrome.permissions.contains(ALL_SITES));
    const have = await chrome.scripting.getRegisteredContentScripts({ ids: [OVERLAY_ID] });
    if (wanted && !have.length) {
      await chrome.scripting.registerContentScripts([
        {
          id: OVERLAY_ID,
          js: ["lib.js", "overlay.js"],
          matches: ["http://*/*", "https://*/*"],
          allFrames: true,
          runAt: "document_idle",
          persistAcrossSessions: true,
        },
      ]);
    } else if (!wanted && have.length) {
      await chrome.scripting.unregisterContentScripts({ ids: [OVERLAY_ID] });
    }
  } catch (e) {
    console.warn("Bystro video detection setup failed:", e && e.message);
  }
}

chrome.permissions.onRemoved.addListener(() => syncDetection());

// ---- context menu ---
const MENU_PAGE = "bystro-download-page";
const MENU_LINK = "bystro-download-link";
const MENU_MEDIA = "bystro-download-media";

chrome.runtime.onInstalled.addListener(async () => {
  const stored = await chrome.storage.sync.get(SETTING_KEYS);
  const missing = {};
  for (const [key, value] of Object.entries(L.DEFAULT_SETTINGS)) {
    if (stored[key] === undefined) missing[key] = value;
  }
  if (Object.keys(missing).length) await chrome.storage.sync.set(missing);

  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: MENU_PAGE,
      title: "Download page with Bystro",
      contexts: ["page"],
    });
    chrome.contextMenus.create({
      id: MENU_LINK,
      title: "Download link with Bystro",
      contexts: ["link"],
    });
    chrome.contextMenus.create({
      id: MENU_MEDIA,
      title: "Download media with Bystro",
      contexts: ["image", "video", "audio"],
    });
  });
  chrome.alarms.create(STATUS_ALARM, { periodInMinutes: 1 });
  refreshStatus();
  syncDetection();
});

chrome.runtime.onStartup.addListener(() => {
  chrome.alarms.create(STATUS_ALARM, { periodInMinutes: 1 });
  refreshStatus();
  syncDetection();
});
chrome.alarms.onAlarm.addListener((a) => {
  if (a.name === STATUS_ALARM) refreshStatus();
});
chrome.storage.onChanged.addListener((changes, area) => {
  if (area === "local" && changes.rpcToken) refreshStatus();
  if (area === "sync" && changes.detectMedia) syncDetection();
});

// The menu entries go straight to Bystro, regardless of the auto-intercept setting. The page
// entry sends the page address: Bystro's engine finds the media on video pages (yt-dlp), and
// handles manifests, magnet links and file-sharing pages. Links may be http(s), ftp(s) or magnet.
chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  let url;
  let what;
  if (info.menuItemId === MENU_PAGE) {
    url = info.pageUrl || (tab && tab.url);
    what = "Page";
  } else if (info.menuItemId === MENU_LINK) {
    url = info.linkUrl;
    what = "Link";
  } else if (info.menuItemId === MENU_MEDIA) {
    url = info.srcUrl;
    what = "Media";
  } else return;
  if (!L.isSendableUrl(url)) {
    showNotification(
      "Bystro",
      /^(blob|data):/i.test(url || "")
        ? "This media is a blob: or data: URL that only exists inside the page, so Bystro cannot download it."
        : "Only http, https, ftp and magnet links can be downloaded with Bystro."
    );
    return;
  }
  try {
    await sendToBystro({ url, referrer: L.isInterceptableUrl(info.pageUrl) ? info.pageUrl : "" });
    showNotification("Bystro download started", `${what} sent to Bystro`);
  } catch (err) {
    showNotification("Bystro could not start the download", failureMessage(err));
  }
});

// ---- messages from the popup -----------------------------------------------------------

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  // Only our own extension pages may talk to the worker.
  if (sender.id !== chrome.runtime.id) return false;

  if (message.type === "status") {
    refreshStatus().then((r) => sendResponse({ state: r.state, message: r.message }));
    return true;
  }
  if (message.type === "getMedia") {
    // Our own pages only (the popup); a content script, whose sender.url is the web page, never
    // reads the list.
    if (!sender.url || !sender.url.startsWith(chrome.runtime.getURL(""))) return false;
    const tabId = Number(message.tabId);
    if (!Number.isInteger(tabId)) return false;
    withMediaLock(() => loadMedia(tabId)).then(
      (items) => sendResponse({ items }),
      () => sendResponse({ items: [] })
    );
    return true;
  }
  if (message.type === "videoDownload") {
    // From overlay.js. The page address comes from the browser (sender.tab), never from the
    // page; only the video's own address is taken from the message and it is validated.
    if (!sender.tab || !L.isInterceptableUrl(sender.tab.url)) return false;
    getSettings()
      .then(async (settings) => {
        if (!settings.detectMedia) return { ok: false, message: "Video detection is off." };
        const target = L.chooseVideoTarget(message.mediaUrl, sender.tab.url);
        if (!target) return { ok: false, message: "Nothing downloadable on this page." };
        return sendItemMessage({ url: target.url, referrer: sender.tab.url });
      })
      .then(sendResponse);
    return true;
  }
  if (message.type === "sendUrl") {
    if (!L.isInterceptableUrl(message.url)) {
      sendResponse({ ok: false, message: "Enter a valid http or https URL." });
      return false;
    }
    sendToBystro({ url: message.url })
      .then(() => sendResponse({ ok: true }))
      .catch((err) => sendResponse({ ok: false, message: failureMessage(err) }));
    return true;
  }
  if (message.type === "sendItem") {
    sendItemMessage(message).then(sendResponse);
    return true;
  }
  if (message.type === "sendBatch") {
    // Runs here (not in the popup) so closing the popup does not abort the batch. Progress is
    // pushed to the popup while it is open; the final response carries every result.
    const items = Array.isArray(message.items) ? message.items.slice(0, S.MAX_ITEMS) : [];
    S.sendSequential(items, (item) => sendItemMessage({ ...item, referrer: message.pageUrl }), {
      onResult: (index, result) => {
        chrome.runtime.sendMessage({ type: "batchProgress", index, result }).catch(() => {});
      },
    }).then((results) => sendResponse({ results }));
    return true;
  }
  return false;
});

// Page and item sends accept http(s), ftp(s) and magnet. Everything is validated here, not in
// the popup, because the item list originally came from an untrusted web page.
async function sendItemMessage(m) {
  if (!m || !L.isSendableUrl(m.url)) {
    return { ok: false, message: "Not a supported link (http, https, ftp, magnet)." };
  }
  try {
    await sendToBystro({
      url: m.url,
      filename: S.filenameHint(m),
      referrer: L.isInterceptableUrl(m.referrer) && L.isInterceptableUrl(m.url) ? m.referrer : "",
    });
    return { ok: true };
  } catch (err) {
    return { ok: false, state: err.state, message: failureMessage(err) };
  }
}
