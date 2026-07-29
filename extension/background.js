// Bystro Browser Extension - Background Service Worker
// Intercepts downloads and sends to local Bystro daemon

const RPC_URL = 'http://127.0.0.1:18442';
const STORAGE_KEYS = {
  disabledDomains: 'disabledDomains',
  autoIntercept: 'autoIntercept',
  minFileSize: 'minFileSize' // in bytes
};

const DEFAULT_SETTINGS = {
  disabledDomains: [],
  autoIntercept: true,
  minFileSize: 1024 * 1024 // 1 MB minimum
};

// Initialize default settings
chrome.runtime.onInstalled.addListener(async () => {
  const stored = await chrome.storage.sync.get(STORAGE_KEYS);
  const toSet = {};
  Object.entries(DEFAULT_SETTINGS).forEach(([key, value]) => {
    if (stored[key] === undefined) {
      toSet[key] = value;
    }
  });
  if (Object.keys(toSet).length > 0) {
    await chrome.storage.sync.set(toSet);
  }
});

// Get settings
async function getSettings() {
  const stored = await chrome.storage.sync.get(STORAGE_KEYS);
  return {
    disabledDomains: stored.disabledDomains || DEFAULT_SETTINGS.disabledDomains,
    autoIntercept: stored.autoIntercept !== false,
    minFileSize: stored.minFileSize || DEFAULT_SETTINGS.minFileSize
  };
}

// Check if domain is disabled
function isDomainDisabled(url, disabledDomains) {
  try {
    const hostname = new URL(url).hostname;
    return disabledDomains.some(domain => hostname === domain || hostname.endsWith('.' + domain));
  } catch {
    return false;
  }
}

// Get cookies for a URL (to pass auth to Bystro)
async function getCookiesForUrl(url) {
  try {
    const cookies = await chrome.cookies.getAll({ url });
    return cookies.map(c => `${c.name}=${c.value}`).join('; ');
  } catch {
    return '';
  }
}

// Send download to Bystro RPC daemon
async function sendToBystro(downloadItem, settings) {
  const payload = {
    jsonrpc: '2.0',
    method: 'catch_download',
    params: {
      url: downloadItem.url,
      filename: downloadItem.filename.split('/').pop(),
      size: downloadItem.totalBytes || downloadItem.fileSize || 0,
      referrer: downloadItem.referrer,
      cookies: await getCookiesForUrl(downloadItem.url)
    },
    id: Date.now()
  };

  try {
    const response = await fetch(RPC_URL, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });

    const data = await response.json();

    if (data.result?.status === 'queued') {
      return { success: true, downloadId: data.result.download_id };
    } else {
      throw new Error(data.error?.message || 'Unknown RPC error');
    }
  } catch (error) {
    console.error('Bystro RPC error:', error);
    throw error;
  }
}

// Show notification
function showNotification(title, message) {
  chrome.notifications.create({
    type: 'basic',
    iconUrl: 'icons/icon-48.png',
    title,
    message,
    priority: 1
  });
}

// Handle download interception
chrome.downloads.onCreated.addListener(async (downloadItem) => {
  // Skip if already handled or incomplete
  if (downloadItem.state === 'complete' || downloadItem.state === 'interrupted') {
    return;
  }

  const settings = await getSettings();

  // Check if auto-intercept is enabled
  if (!settings.autoIntercept) {
    return;
  }

  // Check minimum file size
  const fileSize = downloadItem.totalBytes || downloadItem.fileSize || 0;
  if (fileSize > 0 && fileSize < settings.minFileSize) {
    return;
  }

  // Check disabled domains
  if (isDomainDisabled(downloadItem.url, settings.disabledDomains)) {
    return;
  }

  // Pause Chrome's download
  try {
    await chrome.downloads.pause(downloadItem.id);
  } catch (e) {
    // Download might already be paused or completed
    console.log('Could not pause download:', e);
    return;
  }

  // Send to Bystro
  try {
    const result = await sendToBystro(downloadItem, settings);

    if (result.success) {
      // Cancel Chrome's download - Bystro will handle it
      await chrome.downloads.cancel(downloadItem.id);

      showNotification(
        'Bystro Download Started',
        `${downloadItem.filename.split('/').pop()} sent to Bystro for acceleration`
      );

      console.log('Download sent to Bystro:', result.downloadId);
    }
  } catch (error) {
    // On error, resume Chrome's download
    try {
      await chrome.downloads.resume(downloadItem.id);
    } catch {
      // Ignore resume errors
    }
    showNotification(
      'Bystro Unavailable',
      'Falling back to browser download. Is Bystro running?'
    );
  }
});

// Context menu: "Download with Bystro"
chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({
    id: 'bystro-download-link',
    title: 'Download with Bystro',
    contexts: ['link', 'image', 'video', 'audio'],
    documentUrlPatterns: ['<all_urls>']
  });

  chrome.contextMenus.create({
    id: 'bystro-download-page',
    title: 'Download Page with Bystro',
    contexts: ['page'],
    documentUrlPatterns: ['<all_urls>']
  });
});

chrome.contextMenus.onClicked.addListener(async (info) => {
  if (info.menuItemId === 'bystro-download-link' && info.linkUrl) {
    chrome.downloads.download({ url: info.linkUrl });
  } else if (info.menuItemId === 'bystro-download-page') {
    // Could implement page media extraction here
    showNotification('Bystro', 'Page download not yet implemented');
  }
});

// Ping Bystro to check if running
async function pingBystro() {
  try {
    const res = await fetch(RPC_URL, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ jsonrpc: '2.0', method: 'ping', id: 1 })
    });
    const data = await res.json();
    return data.result === 'pong';
  } catch {
    return false;
  }
}

// Listen for messages from popup
chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (message.type === 'ping') {
    pingBystro().then(running => sendResponse({ running }));
    return true; // async
  }

  if (message.type === 'getSettings') {
    getSettings().then(settings => sendResponse(settings));
    return true;
  }

  if (message.type === 'updateSettings') {
    chrome.storage.sync.set(message.settings).then(() => sendResponse({ ok: true }));
    return true;
  }
});

console.log('Bystro extension background worker started');