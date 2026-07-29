// Bystro Extension Popup Script

const RPC_URL = 'http://127.0.0.1:18442';

const STORAGE_KEYS = {
  disabledDomains: 'disabledDomains',
  autoIntercept: 'autoIntercept',
  minFileSize: 'minFileSize'
};

const DEFAULT_SETTINGS = {
  disabledDomains: [],
  autoIntercept: true,
  minFileSize: 1024 * 1024 // 1 MB
};

const statusEl = document.getElementById('status');
const statusTextEl = document.getElementById('status-text');
const toggleAutoEl = document.getElementById('toggle-auto');
const minSizeEl = document.getElementById('min-size');
const openAppEl = document.getElementById('open-app');
const openOptionsEl = document.getElementById('open-options');
const reportIssueEl = document.getElementById('report-issue');

let currentSettings = { ...DEFAULT_SETTINGS };

async function loadSettings() {
  const stored = await chrome.storage.sync.get(STORAGE_KEYS);
  currentSettings = {
    disabledDomains: stored.disabledDomains || DEFAULT_SETTINGS.disabledDomains,
    autoIntercept: stored.autoIntercept !== false,
    minFileSize: stored.minFileSize || DEFAULT_SETTINGS.minFileSize
  };
  updateUI();
}

function updateUI() {
  // Auto-intercept toggle
  toggleAutoEl.classList.toggle('active', currentSettings.autoIntercept);
  toggleAutoEl.setAttribute('aria-pressed', currentSettings.autoIntercept);

  // Min size select
  minSizeEl.value = String(currentSettings.minFileSize);
}

async function saveSettings() {
  await chrome.storage.sync.set({
    disabledDomains: currentSettings.disabledDomains,
    autoIntercept: currentSettings.autoIntercept,
    minFileSize: currentSettings.minFileSize
  });
}

// Ping Bystro daemon
async function checkDaemon() {
  try {
    const response = await fetch(RPC_URL, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ jsonrpc: '2.0', method: 'ping', id: 1 })
    });
    const data = await response.json();
    return data.result === 'pong';
  } catch {
    return false;
  }
}

async function updateDaemonStatus() {
  const running = await checkDaemon();
  statusEl.className = 'status ' + (running ? 'running' : 'stopped');
  statusTextEl.textContent = running
    ? 'Bystro daemon running'
    : 'Bystro daemon not running — start the app to enable acceleration';
}

toggleAutoEl.addEventListener('click', async () => {
  currentSettings.autoIntercept = !currentSettings.autoIntercept;
  await saveSettings();
  updateUI();
});

minSizeEl.addEventListener('change', async () => {
  currentSettings.minFileSize = parseInt(minSizeEl.value, 10);
  await saveSettings();
});

openAppEl.addEventListener('click', () => {
  // Open the Tauri app via custom protocol
  window.location.href = 'bystro://';
  window.close();
});

openOptionsEl.addEventListener('click', () => {
  chrome.runtime.openOptionsPage();
  window.close();
});

reportIssueEl.addEventListener('click', (e) => {
  e.preventDefault();
  chrome.tabs.create({ url: 'https://github.com/jswithpreston/Bystro/issues/new' });
  window.close();
});

// Initialize
loadSettings();
updateDaemonStatus();

// Re-check daemon every 10 seconds
setInterval(updateDaemonStatus, 10000);