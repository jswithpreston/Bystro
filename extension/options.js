// Bystro Extension Options Page Script
const L = BystroLib;

const toggleAutoEl = document.getElementById("toggle-auto");
const confirmModeEl = document.getElementById("confirm-mode");
const toggleCookiesEl = document.getElementById("toggle-cookies");
const toggleLaunchEl = document.getElementById("toggle-launch");
const toggleDetectEl = document.getElementById("toggle-detect");
const minSizeEl = document.getElementById("min-size");
const domainInputEl = document.getElementById("domain-input");
const addDomainEl = document.getElementById("add-domain");
const domainListEl = document.getElementById("domain-list");
const rpcUrlEl = document.getElementById("rpc-url");
const resetSettingsEl = document.getElementById("reset-settings");
const saveSettingsEl = document.getElementById("save-settings");
const tokenInputEl = document.getElementById("token-input");
const pairBtnEl = document.getElementById("pair-btn");
const pairStatusEl = document.getElementById("pair-status");

const ALL_SITES = { origins: ["<all_urls>"] };
let currentSettings = { ...L.DEFAULT_SETTINGS };

rpcUrlEl.value = L.RPC_URL;

async function loadSettings() {
  currentSettings = L.normalizeSettings(
    await chrome.storage.sync.get(Object.keys(L.DEFAULT_SETTINGS))
  );
  // The cookie setting only means something while the permission is actually granted.
  if (!(await chrome.permissions.contains(ALL_SITES))) {
    currentSettings.sendCookies = false;
    currentSettings.detectMedia = false;
  }
  updateUI();
}

function updateUI() {
  toggleAutoEl.classList.toggle("active", currentSettings.autoIntercept);
  toggleAutoEl.setAttribute("aria-pressed", String(currentSettings.autoIntercept));
  confirmModeEl.value = currentSettings.confirmMode;
  toggleCookiesEl.classList.toggle("active", currentSettings.sendCookies);
  toggleCookiesEl.setAttribute("aria-pressed", String(currentSettings.sendCookies));
  toggleLaunchEl.classList.toggle("active", currentSettings.autoLaunch);
  toggleLaunchEl.setAttribute("aria-pressed", String(currentSettings.autoLaunch));
  toggleDetectEl.classList.toggle("active", currentSettings.detectMedia);
  toggleDetectEl.setAttribute("aria-pressed", String(currentSettings.detectMedia));
  minSizeEl.value = String(currentSettings.minFileSize);

  // textContent / createElement only: never build markup from stored values.
  domainListEl.replaceChildren();
  currentSettings.disabledDomains.forEach((domain) => {
    const tag = document.createElement("div");
    tag.className = "domain-tag";
    const label = document.createElement("span");
    label.textContent = domain;
    const btn = document.createElement("button");
    btn.textContent = "\u00d7";
    btn.setAttribute("aria-label", "Remove " + domain);
    btn.addEventListener("click", () => removeDomain(domain));
    tag.append(label, btn);
    domainListEl.appendChild(tag);
  });
}

async function saveSettings() {
  await chrome.storage.sync.set(L.sanitizeSettingsUpdate(currentSettings));
}

function removeDomain(domain) {
  currentSettings.disabledDomains = currentSettings.disabledDomains.filter((d) => d !== domain);
  updateUI();
  saveSettings();
}

function addDomain() {
  const domain = domainInputEl.value.trim().toLowerCase();
  if (!domain) return;
  if (!L.isDomain(domain)) {
    alert("Please enter a valid domain (e.g., example.com)");
    return;
  }
  if (currentSettings.disabledDomains.length >= L.MAX_DISABLED_DOMAINS) {
    alert("Too many disabled domains (limit " + L.MAX_DISABLED_DOMAINS + ").");
    return;
  }
  if (!currentSettings.disabledDomains.includes(domain)) {
    currentSettings.disabledDomains.push(domain);
    currentSettings.disabledDomains.sort();
    domainInputEl.value = "";
    updateUI();
    saveSettings();
  }
}

async function resetSettings() {
  if (!confirm("Reset all settings to defaults? The pairing token is kept.")) return;
  await chrome.storage.sync.clear();
  await chrome.permissions.remove(ALL_SITES).catch(() => {});
  currentSettings = { ...L.DEFAULT_SETTINGS };
  updateUI();
  await saveSettings();
}

// ---- pairing ---------------------------------------------------------------------------

function setPairStatus(text, ok) {
  pairStatusEl.textContent = text;
  pairStatusEl.style.color = ok === undefined ? "#888" : ok ? "#00d4aa" : "#ff6b6b";
}

async function pair() {
  const token = tokenInputEl.value.trim();
  if (!token) {
    setPairStatus("Paste the token from the Bystro app first.", false);
    return;
  }
  setPairStatus("Checking...");
  const r = await L.rpc("ping", {}, token);
  if (r.state === "ok") {
    await chrome.storage.local.set({ rpcToken: token });
    tokenInputEl.value = "";
    setPairStatus("Paired. Downloads will now be sent to Bystro.", true);
  } else if (r.state === "unauthorized") {
    setPairStatus("Bystro rejected that token. Copy it again from Browser Integration.", false);
  } else if (r.state === "unreachable") {
    setPairStatus("Bystro is not running. Start the app and try again.", false);
  } else {
    setPairStatus(r.message || "Unexpected response from Bystro.", false);
  }
}

async function showPairState() {
  const { rpcToken } = await chrome.storage.local.get("rpcToken");
  if (!rpcToken) return setPairStatus("Not paired yet.");
  const r = await L.rpc("ping", {}, rpcToken);
  if (r.state === "ok") setPairStatus("Paired and connected.", true);
  else if (r.state === "unauthorized")
    setPairStatus("Saved token is no longer valid. Paste a new one.", false);
  else setPairStatus("Paired, but Bystro is not reachable right now.");
}

// ---- wiring ----------------------------------------------------------------------------

toggleAutoEl.addEventListener("click", async () => {
  currentSettings.autoIntercept = !currentSettings.autoIntercept;
  updateUI();
  await saveSettings();
});

toggleLaunchEl.addEventListener("click", async () => {
  currentSettings.autoLaunch = !currentSettings.autoLaunch;
  updateUI();
  await saveSettings();
});

confirmModeEl.addEventListener("change", async () => {
  currentSettings.confirmMode = confirmModeEl.value;
  updateUI();
  await saveSettings();
});

// Cookies and video detection share the one all-sites permission: it is requested when the first
// of them is switched on and given back only when both are off.
async function releaseAllSitesIfUnused() {
  if (!currentSettings.sendCookies && !currentSettings.detectMedia) {
    await chrome.permissions.remove(ALL_SITES).catch(() => {});
  }
}

toggleCookiesEl.addEventListener("click", async () => {
  if (currentSettings.sendCookies) {
    currentSettings.sendCookies = false;
    await releaseAllSitesIfUnused();
  } else {
    // Must run inside the click handler (user gesture).
    currentSettings.sendCookies = await chrome.permissions.request(ALL_SITES);
  }
  updateUI();
  await saveSettings();
});

toggleDetectEl.addEventListener("click", async () => {
  if (currentSettings.detectMedia) {
    currentSettings.detectMedia = false;
    await releaseAllSitesIfUnused();
  } else {
    currentSettings.detectMedia = await chrome.permissions.request(ALL_SITES);
  }
  updateUI();
  await saveSettings();
});

minSizeEl.addEventListener("change", async () => {
  currentSettings.minFileSize = parseInt(minSizeEl.value, 10);
  await saveSettings();
});

addDomainEl.addEventListener("click", addDomain);
domainInputEl.addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    addDomain();
  }
});
pairBtnEl.addEventListener("click", pair);
tokenInputEl.addEventListener("keydown", (e) => {
  if (e.key === "Enter") pair();
});
saveSettingsEl.addEventListener("click", saveSettings);
resetSettingsEl.addEventListener("click", resetSettings);

loadSettings();
showPairState();
