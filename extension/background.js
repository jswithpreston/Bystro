// Bystro Browser Extension - background worker (service worker in Chrome, event page in
// Firefox). Intercepts browser downloads and hands them to the local Bystro daemon.

if (typeof importScripts === "function") importScripts("lib.js"); // Firefox loads it via manifest
const L = self.BystroLib;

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
    cookies: settings.sendCookies ? await getCookiesForUrl(url) : "",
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

// ---- context menu ----------------------------------------------------------------------

chrome.runtime.onInstalled.addListener(async () => {
  const stored = await chrome.storage.sync.get(SETTING_KEYS);
  const missing = {};
  for (const [key, value] of Object.entries(L.DEFAULT_SETTINGS)) {
    if (stored[key] === undefined) missing[key] = value;
  }
  if (Object.keys(missing).length) await chrome.storage.sync.set(missing);

  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: "bystro-download-link",
      title: "Download with Bystro",
      contexts: ["link", "image", "video", "audio"],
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

// "Download with Bystro" goes straight to Bystro, regardless of the auto-intercept setting.
chrome.contextMenus.onClicked.addListener(async (info) => {
  if (info.menuItemId !== "bystro-download-link") return;
  const url = info.linkUrl || info.srcUrl;
  if (!L.isInterceptableUrl(url)) {
    showNotification("Bystro", "Only http and https links can be downloaded with Bystro.");
    return;
  }
  try {
    await sendToBystro({ url, referrer: info.pageUrl });
    showNotification("Bystro download started", "Link sent to Bystro");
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
  return false;
});
