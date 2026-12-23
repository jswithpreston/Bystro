// Bystro Extension Popup Script
const L = BystroLib;

const statusEl = document.getElementById("status");
const statusTextEl = document.getElementById("status-text");
const toggleAutoEl = document.getElementById("toggle-auto");
const minSizeEl = document.getElementById("min-size");
const sendUrlEl = document.getElementById("send-url");
const sendBtnEl = document.getElementById("send-btn");
const sendResultEl = document.getElementById("send-result");
const openOptionsEl = document.getElementById("open-options");
const reportIssueEl = document.getElementById("report-issue");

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
  const [cls, text] = STATUS_TEXT[state] || STATUS_TEXT.error;
  statusEl.className = "status " + cls;
  statusTextEl.textContent = text;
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
