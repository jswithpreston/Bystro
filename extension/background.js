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

// Throws an Error whose `.state` is the failing RPC state.
async function sendToBystro({ url, filename, referrer }) {
  const settings = await getSettings();
  const params = L.buildCatchParams({
    url,
    filename,
    referrer,
    cookies: settings.sendCookies && L.isInterceptableUrl(url) ? await getCookiesForUrl(url) : "",
    userAgent: navigator.userAgent,
  });
  const r = await L.rpc("catch_download", params, await getToken());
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

  try {
    await sendToBystro({
      // finalUrl is the post-redirect URL; the filename is often not decided yet at this
      // point, so when it's empty Bystro takes the name from the response headers.
      url: item.finalUrl || item.url,
      filename: L.fileNameFromPath(item.filename),
      referrer: item.referrer,
    });
  } catch (err) {
    console.warn("Bystro could not take the download:", err.message);
    try {
      await chrome.downloads.resume(item.id);
    } catch (e) {
      /* ignore */
    }
    showNotification("Bystro unavailable - using the browser", failureMessage(err));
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
  showNotification(
    "Bystro download started",
    `${L.fileNameFromPath(item.filename) || "File"} sent to Bystro`
  );
});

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
});

chrome.runtime.onStartup.addListener(() => {
  chrome.alarms.create(STATUS_ALARM, { periodInMinutes: 1 });
  refreshStatus();
});
chrome.alarms.onAlarm.addListener((a) => {
  if (a.name === STATUS_ALARM) refreshStatus();
});
chrome.storage.onChanged.addListener((changes, area) => {
  if (area === "local" && changes.rpcToken) refreshStatus();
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
