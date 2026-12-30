// Bystro Extension Popup Script
const L = BystroLib;
const S = BystroScan;

const statusEl = document.getElementById("status");
const statusTextEl = document.getElementById("status-text");
const toggleAutoEl = document.getElementById("toggle-auto");
const minSizeEl = document.getElementById("min-size");
const sendUrlEl = document.getElementById("send-url");
const sendBtnEl = document.getElementById("send-btn");
const sendResultEl = document.getElementById("send-result");
const openOptionsEl = document.getElementById("open-options");
const reportIssueEl = document.getElementById("report-issue");

let daemonState = null; // null until the first status answer
let currentSettings = { ...L.DEFAULT_SETTINGS };

async function loadSettings() {
  currentSettings = L.normalizeSettings(
    await chrome.storage.sync.get(Object.keys(L.DEFAULT_SETTINGS))
  );
  updateUI();
}

function updateUI() {
  toggleAutoEl.classList.toggle("active", currentSettings.autoIntercept);
  toggleAutoEl.setAttribute("aria-pressed", String(currentSettings.autoIntercept));
  minSizeEl.value = String(currentSettings.minFileSize);
}

async function saveSettings() {
  await chrome.storage.sync.set({
    autoIntercept: currentSettings.autoIntercept,
    minFileSize: currentSettings.minFileSize,
  });
}

const STATUS_TEXT = {
  ok: ["running", "Connected to Bystro"],
  unauthorized: [
    "stopped",
    "Bystro is running but not paired. Open Settings and paste the pairing token.",
  ],
  unreachable: ["stopped", "Bystro is not running. Start the app to enable acceleration."],
  error: ["stopped", "Bystro returned an error. Check that the app is up to date."],
};

async function updateDaemonStatus() {
  let state = "unreachable";
  try {
    state = (await chrome.runtime.sendMessage({ type: "status" })).state;
  } catch (e) {
    /* worker not reachable: treat as unreachable */
  }
  const [cls, base] = STATUS_TEXT[state] || STATUS_TEXT.error;
  const text =
    state === "unreachable" && currentSettings.autoLaunch
      ? "Bystro is not running. It starts automatically when a download needs it."
      : base;
  statusEl.className = "status " + cls;
  statusTextEl.textContent = text;
  daemonState = state;
  updatePageButtons();
}

toggleAutoEl.addEventListener("click", async () => {
  currentSettings.autoIntercept = !currentSettings.autoIntercept;
  await saveSettings();
  updateUI();
});

minSizeEl.addEventListener("change", async () => {
  currentSettings.minFileSize = parseInt(minSizeEl.value, 10);
  await saveSettings();
});

sendBtnEl.addEventListener("click", async () => {
  const url = sendUrlEl.value.trim();
  sendResultEl.textContent = "Sending...";
  try {
    const r = await chrome.runtime.sendMessage({ type: "sendUrl", url });
    sendResultEl.textContent = r.ok ? "Sent to Bystro." : r.message;
    if (r.ok) sendUrlEl.value = "";
  } catch (e) {
    sendResultEl.textContent = "Could not reach the extension worker.";
  }
});

openOptionsEl.addEventListener("click", () => {
  chrome.runtime.openOptionsPage();
  window.close();
});

reportIssueEl.addEventListener("click", (e) => {
  e.preventDefault();
  chrome.tabs.create({ url: "https://github.com/jswithpreston/Bystro/issues/new" });
  window.close();
});

loadSettings();
updateDaemonStatus();
setInterval(updateDaemonStatus, 10000);

// ---- the current page ------------------------------------------------------------------
// "Download this page" sends the tab address (the engine resolves video pages, manifests,
// magnet and file-sharing pages). "Find downloads" injects pagescan.collectRaw into the active
// tab ON DEMAND (activeTab is granted by opening this popup; there is no host permission) and
// lists what it found. Everything the page produced is untrusted and rendered with textContent.

const pageUrlEl = document.getElementById("page-url");
const pageBtnEl = document.getElementById("page-btn");
const pageReasonEl = document.getElementById("page-reason");
const findBtnEl = document.getElementById("find-btn");
const findSummaryEl = document.getElementById("find-summary");
const foundEl = document.getElementById("found");
const foundListEl = document.getElementById("found-list");
const selectAllEl = document.getElementById("select-all");
const sendSelectedEl = document.getElementById("send-selected");

let pageTab = null; // { id, url }
let found = []; // processed candidates
let sending = false;
let pageNote = ""; // result of the last "Download this page" click
let rowsForBatch = [];

// TEST SEAM (documented in e2e-firefox/extension.firefox.mjs): when this page is opened as a
// normal browser tab (tabs.getCurrent() returns a tab; a real toolbar popup never does), a
// `?tabId=N` query selects the tab to act on. Never reachable from the toolbar flow.
async function resolveTargetTab() {
  const wanted = Number(new URLSearchParams(location.search).get("tabId"));
  if (Number.isInteger(wanted) && wanted > 0) {
    const self = await chrome.tabs.getCurrent();
    if (self) return chrome.tabs.get(wanted);
  }
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  return tab;
}

const NO_STATUS_REASON = {
  unauthorized:
    "Bystro is running but this extension is not paired. Open Settings and paste the pairing token.",
  unreachable: "Bystro is not running. Start the app first.",
  error: "Bystro returned an error. Check that the app is up to date.",
};

function updatePageButtons() {
  const sendable = !!(pageTab && L.isSendableUrl(pageTab.url));
  let reason = "";
  if (daemonState === null) reason = "Checking Bystro...";
  else if (daemonState !== "ok") reason = NO_STATUS_REASON[daemonState] || NO_STATUS_REASON.error;
  else if (!sendable)
    reason = "This kind of page (about:, file:, extension pages) cannot be downloaded.";
  pageBtnEl.disabled = !!reason || sending;
  pageReasonEl.textContent = reason || pageNote;
  // Scanning is local to the browser; it only needs a normal web page.
  findBtnEl.disabled = !(pageTab && /^https?:/i.test(pageTab.url || "")) || sending;
  updateSendLabel();
}

async function initPage() {
  try {
    pageTab = await resolveTargetTab();
  } catch (e) {
    pageTab = null;
  }
  pageUrlEl.textContent = pageTab && pageTab.url ? pageTab.url : "No page available";
  updatePageButtons();
}

pageBtnEl.addEventListener("click", async () => {
  pageBtnEl.disabled = true;
  pageNote = "Sending...";
  pageReasonEl.textContent = pageNote;
  try {
    const r = await chrome.runtime.sendMessage({
      type: "sendItem",
      url: pageTab.url,
    });
    pageNote = r.ok ? "Page sent to Bystro." : r.message;
  } catch (e) {
    pageNote = "Could not reach the extension worker.";
  }
  updatePageButtons();
});

// ---- detected media (opt-in video detection) -------------------------------------------

const mediaEl = document.getElementById("media");
const mediaListEl = document.getElementById("media-list");
const mediaHintEl = document.getElementById("media-hint");
const enableDetectEl = document.getElementById("enable-detect");

function formatSize(bytes) {
  if (!bytes) return "";
  const units = ["B", "KB", "MB", "GB"];
  let n = bytes;
  let i = 0;
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024;
    i++;
  }
  return (i ? n.toFixed(1) : String(n)) + " " + units[i];
}

function renderMedia(items) {
  mediaListEl.replaceChildren();
  for (const item of items) {
    const li = document.createElement("li");
    const name = document.createElement("span");
    name.className = "name";
    name.textContent = item.name;
    name.title = item.url;
    const badge = document.createElement("span");
    badge.className = "badge";
    badge.textContent = item.kind === "playlist" ? "stream" : formatSize(item.size) || item.type;
    const btn = document.createElement("button");
    btn.className = "btn";
    btn.style.cssText = "margin:0;width:auto;padding:3px 9px";
    btn.textContent = "Download";
    const result = document.createElement("span");
    result.className = "result";
    btn.addEventListener("click", async () => {
      btn.disabled = true;
      result.textContent = "";
      try {
        const r = await chrome.runtime.sendMessage({
          type: "sendItem",
          url: item.url,
          name: item.name,
          referrer: pageTab && pageTab.url,
        });
        result.className = "result " + (r.ok ? "res-ok" : "res-fail");
        result.textContent = r.ok ? "queued" : "failed: " + r.message;
      } catch (e) {
        result.className = "result res-fail";
        result.textContent = "failed";
      }
      btn.disabled = false;
    });
    li.append(name, badge, btn, result);
    mediaListEl.append(li);
  }
  mediaEl.hidden = items.length === 0;
  document.getElementById("media-summary").textContent =
    `Detected on this page (${items.length}) - click to show`;
}

async function refreshMedia() {
  if (!pageTab || !Number.isInteger(pageTab.id)) return;
  try {
    const r = await chrome.runtime.sendMessage({ type: "getMedia", tabId: pageTab.id });
    const items = (r && r.items) || [];
    // Rebuild only when the list changed, so a click in progress is not wiped out.
    const sig = items.map((x) => x.url).join("|");
    if (sig !== refreshMedia.last) {
      refreshMedia.last = sig;
      renderMedia(items);
    }
  } catch (e) {
    /* worker unreachable: leave the list as it is */
  }
}

async function initMedia() {
  const detecting =
    currentSettings.detectMedia && (await chrome.permissions.contains({ origins: ["<all_urls>"] }));
  mediaHintEl.hidden = detecting || !(pageTab && /^https?:/i.test(pageTab.url || ""));
  if (!detecting) return;
  refreshMedia();
  setInterval(refreshMedia, 2500);
}

enableDetectEl.addEventListener("click", (e) => {
  e.preventDefault();
  chrome.runtime.openOptionsPage();
  window.close();
});

function selectedItems() {
  return [...foundListEl.querySelectorAll("input[type=checkbox]:checked")].map(
    (cb) => found[Number(cb.dataset.index)]
  );
}

function updateSendLabel() {
  const n = selectedItems().length;
  sendSelectedEl.textContent = `Send ${n} to Bystro`;
  sendSelectedEl.disabled = n === 0 || sending || daemonState !== "ok";
  sendSelectedEl.title = daemonState !== "ok" ? "Bystro is not running or not paired" : "";
}

function renderFound() {
  foundListEl.replaceChildren();
  found.forEach((item, i) => {
    const li = document.createElement("li");
    const cb = document.createElement("input");
    cb.type = "checkbox";
    cb.dataset.index = String(i);
    cb.setAttribute("aria-label", item.name);
    cb.addEventListener("change", updateSendLabel);
    const name = document.createElement("span");
    name.className = "name";
    name.textContent = item.name;
    name.title = item.url;
    const host = document.createElement("span");
    host.className = "host";
    host.textContent = item.host;
    const badge = document.createElement("span");
    badge.className = "badge";
    badge.textContent = item.type;
    const result = document.createElement("span");
    result.className = "result";
    li.append(cb, name, host, badge, result);
    foundListEl.append(li);
  });
  foundEl.hidden = found.length === 0;
  selectAllEl.checked = false;
  updateSendLabel();
}

findBtnEl.addEventListener("click", async () => {
  findSummaryEl.textContent = "Looking...";
  try {
    const [injection] = await chrome.scripting.executeScript({
      target: { tabId: pageTab.id },
      func: S.collectRaw,
    });
    const processed = S.processRaw(injection.result);
    found = processed.items;
    const notes = [];
    if (processed.skippedBlob)
      notes.push(
        `${processed.skippedBlob} blob:/data: media item(s) skipped: they only exist inside the page and cannot be downloaded`
      );
    if (processed.truncated) notes.push(`list capped at ${S.MAX_ITEMS}`);
    findSummaryEl.textContent =
      `Found ${found.length} download(s).` + (notes.length ? " " + notes.join("; ") + "." : "");
    renderFound();
  } catch (e) {
    findSummaryEl.textContent = "Could not scan this page: " + (e && e.message ? e.message : e);
  }
});

selectAllEl.addEventListener("change", () => {
  for (const cb of foundListEl.querySelectorAll("input[type=checkbox]"))
    cb.checked = selectAllEl.checked;
  updateSendLabel();
});

chrome.runtime.onMessage.addListener((m) => {
  if (!m || m.type !== "batchProgress") return;
  const li = rowsForBatch[m.index];
  if (li) showResult(li, m.result);
});

function showResult(li, r) {
  const el = li.querySelector(".result");
  el.className = "result " + (r.ok ? "res-ok" : "res-fail");
  el.textContent = r.ok ? "queued" : "failed: " + r.message;
}

sendSelectedEl.addEventListener("click", async () => {
  const picks = [...foundListEl.querySelectorAll("input[type=checkbox]:checked")];
  const items = picks.map((cb) => found[Number(cb.dataset.index)]);
  if (!items.length) return;
  sending = true;
  updatePageButtons();
  // Progress messages carry the position in this batch; map it back to the list rows.
  rowsForBatch = picks.map((cb) => cb.closest("li"));
  try {
    const r = await chrome.runtime.sendMessage({
      type: "sendBatch",
      items: items.map(({ url, name, type }) => ({ url, name, type })),
      pageUrl: pageTab.url,
    });
    r.results.forEach((res, i) => showResult(rowsForBatch[i], res));
  } catch (e) {
    findSummaryEl.textContent = "Could not reach the extension worker.";
  }
  sending = false;
  updatePageButtons();
});

initPage().then(async () => {
  await loadSettings();
  initMedia();
});
