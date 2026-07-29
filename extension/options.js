// Bystro Extension Options Page Script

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

const toggleAutoEl = document.getElementById('toggle-auto');
const minSizeEl = document.getElementById('min-size');
const domainInputEl = document.getElementById('domain-input');
const addDomainEl = document.getElementById('add-domain');
const domainListEl = document.getElementById('domain-list');
const rpcUrlEl = document.getElementById('rpc-url');
const saveSettingsEl = document.getElementById('save-settings');
const resetSettingsEl = document.getElementById('reset-settings');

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

  // Domain list
  domainListEl.innerHTML = '';
  currentSettings.disabledDomains.forEach(domain => {
    const tag = document.createElement('div');
    tag.className = 'domain-tag';
    tag.innerHTML = `
      <span>${domain}</span>
      <button data-domain="${domain}" aria-label="Remove ${domain}">&times;</button>
    `;
    domainListEl.appendChild(tag);
  });

  // Add click handlers for remove buttons
  domainListEl.querySelectorAll('button[data-domain]').forEach(btn => {
    btn.addEventListener('click', () => removeDomain(btn.dataset.domain));
  });
}

async function saveSettings() {
  await chrome.storage.sync.set({
    disabledDomains: currentSettings.disabledDomains,
    autoIntercept: currentSettings.autoIntercept,
    minFileSize: currentSettings.minFileSize
  });
  // Notify background script
  chrome.runtime.sendMessage({ type: 'updateSettings', settings: currentSettings });
}

function removeDomain(domain) {
  currentSettings.disabledDomains = currentSettings.disabledDomains.filter(d => d !== domain);
  updateUI();
  saveSettings();
}

function addDomain() {
  const domain = domainInputEl.value.trim().toLowerCase();
  if (!domain) return;

  // Validate domain format
  const domainRegex = /^[a-z0-9][a-z0-9-]*(\.[a-z0-9][a-z0-9-]*)*$/i;
  if (!domainRegex.test(domain)) {
    alert('Please enter a valid domain (e.g., example.com)');
    return;
  }

  if (!currentSettings.disabledDomains.includes(domain)) {
    currentSettings.disabledDomains.push(domain);
    currentSettings.disabledDomains.sort();
    domainInputEl.value = '';
    updateUI();
    saveSettings();
  }
}

async function resetSettings() {
  if (confirm('Reset all settings to defaults? This cannot be undone.')) {
    currentSettings = { ...DEFAULT_SETTINGS };
    await chrome.storage.sync.clear();
    updateUI();
    await saveSettings();
  }
}

toggleAutoEl.addEventListener('click', async () => {
  currentSettings.autoIntercept = !currentSettings.autoIntercept;
  updateUI();
  await saveSettings();
});

minSizeEl.addEventListener('change', async () => {
  currentSettings.minFileSize = parseInt(minSizeEl.value, 10);
  await saveSettings();
});

addDomainEl.addEventListener('click', addDomain);

domainInputEl.addEventListener('keydown', (e) => {
  if (e.key === 'Enter') {
    e.preventDefault();
    addDomain();
  }
});

saveSettingsEl.addEventListener('click', saveSettings);
resetSettingsEl.addEventListener('click', resetSettings);

// Initialize
loadSettings();