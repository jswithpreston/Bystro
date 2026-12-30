// Bystro confirm window (IDM style). Opened by the background script right after it handed a
// browser download to Bystro. The download is ALREADY running; this window only decides whether
// to keep it (Start download) or stop it and delete what was written (Cancel). Closing the
// window with the X keeps the download. Everything is rendered with textContent: the file name
// and URL come from the web.
(function () {
  "use strict";
  const L = BystroLib;
  const POLL_MS = 700;
  const ID_RE = /^[0-9a-f-]{36}$/i;

  const $ = (id) => document.getElementById(id);
  const nameEl = $("name");
  const hostEl = $("host");
  const barEl = $("bar");
  const fillEl = $("fill");
  const percentEl = $("percent");
  const sizeEl = $("size");
  const speedEl = $("speed");
  const folderEl = $("folder");
  const stateEl = $("state");
  const noteEl = $("note");
  const alertEl = $("alert");
  const startBtn = $("start");
  const cancelBtn = $("cancel");

  const id = new URLSearchParams(location.search).get("id") || "";
  let timer = null;
  let stopped = false;
  let busy = false;
  let last = null; // { at, bytes } previous sample for the speed
  let speed = 0;

  function fmtBytes(n) {
    if (!Number.isFinite(n) || n < 0) return "";
    const u = ["B", "KB", "MB", "GB", "TB"];
    let i = 0;
    let v = n;
    while (v >= 1024 && i < u.length - 1) {
      v /= 1024;
      i++;
    }
    return (i === 0 ? String(Math.round(v)) : v.toFixed(v >= 100 ? 0 : 1)) + " " + u[i];
  }

  function hostOf(url) {
    try {
      return new URL(url).host;
    } catch (e) {
      return "";
    }
  }

  function showAlert(text) {
    alertEl.textContent = text || "";
    alertEl.hidden = !text;
  }

  function stopPolling() {
    stopped = true;
    if (timer) clearTimeout(timer);
    timer = null;
  }

  function invalid() {
    stopPolling();
    nameEl.textContent = "Invalid download";
    startBtn.hidden = true;
    cancelBtn.textContent = "Close";
    cancelBtn.onclick = () => window.close();
    showAlert("This window was opened without a valid download id.");
  }

  function render(st) {
    nameEl.textContent = st.name ? st.name : "Resolving name...";
    hostEl.textContent = hostOf(st.url);
    const total = Number(st.total_size) || 0;
    const done = Number(st.downloaded) || 0;
    const now = Date.now();
    if (last && now > last.at && done >= last.bytes) {
      const inst = ((done - last.bytes) * 1000) / (now - last.at);
      speed = speed ? speed * 0.5 + inst * 0.5 : inst;
    }
    last = { at: now, bytes: done };
    const pct = total > 0 ? Math.min(100, Math.floor((done * 100) / total)) : 0;
    if (total > 0) {
      fillEl.classList.remove("unknown");
      fillEl.style.width = pct + "%";
      percentEl.textContent = pct + "%";
      sizeEl.textContent = fmtBytes(done) + " of " + fmtBytes(total);
    } else {
      fillEl.classList.add("unknown");
      percentEl.textContent = "";
      sizeEl.textContent = "Size unknown" + (done > 0 ? " (" + fmtBytes(done) + " so far)" : "");
    }
    barEl.setAttribute("aria-valuenow", String(pct));
    const s = String(st.status || "").toLowerCase();
    const live = s === "downloading" || s === "active" || s === "resolving" || s === "queued";
    speedEl.textContent = live && speed > 0 ? fmtBytes(speed) + "/s" : "";
    folderEl.textContent = st.save_dir ? "Save to: " + st.save_dir : "";
    if (s === "failed" || s === "error") {
      stateEl.textContent = "Failed" + (st.error ? ": " + st.error : "");
      showAlert(st.error ? "Download failed: " + st.error : "Download failed");
    } else {
      showAlert("");
      stateEl.textContent =
        s === "paused"
          ? "Paused"
          : s === "finished" || s === "completed" || s === "complete" || s === "done"
            ? "Finished"
            : "Downloading";
    }
  }

  async function token() {
    const o = await chrome.storage.local.get("rpcToken");
    return o.rpcToken || "";
  }

  async function call(method) {
    return L.rpc(method, { id }, await token());
  }

  async function poll() {
    if (stopped) return;
    try {
      const r = await call("download_status");
      if (stopped) return;
      if (r.state === "ok" && r.result) {
        noteEl.textContent = "";
        render(r.result);
      } else if (r.state === "unreachable") {
        noteEl.textContent =
          "Bystro is not reachable right now. The buttons still work once it is back.";
      } else if (r.state === "unauthorized") {
        noteEl.textContent = "This extension is not paired with Bystro.";
      } else {
        noteEl.textContent = r.message || "Could not read the download status.";
      }
    } catch (e) {
      noteEl.textContent = "Could not read the download status.";
    }
    if (!stopped) timer = setTimeout(poll, POLL_MS);
  }

  async function act(method, okText) {
    if (busy) return;
    busy = true;
    startBtn.disabled = true;
    cancelBtn.disabled = true;
    try {
      const r = await call(method);
      if (r.state === "ok") {
        stopPolling();
        if (okText) stateEl.textContent = okText;
        showAlert("");
        noteEl.textContent = "";
        if (method === "discard_download") setTimeout(() => window.close(), 500);
        else window.close();
        return;
      }
      showAlert(
        r.state === "unreachable"
          ? "Bystro is not reachable. Try again in a moment."
          : r.message || "That did not work."
      );
    } finally {
      busy = false;
      if (!stopped) {
        startBtn.disabled = false;
        cancelBtn.disabled = false;
      }
    }
  }

  if (!ID_RE.test(id)) {
    invalid();
    return;
  }
  startBtn.addEventListener("click", () => act("confirm_download", "Started"));
  cancelBtn.addEventListener("click", () => act("discard_download", "Cancelled and removed"));
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") cancelBtn.click();
  });
  window.addEventListener("unload", stopPolling);
  startBtn.focus();
  poll();
})();
