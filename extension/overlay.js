// Bystro: a small "Download with Bystro" button that appears over a playing video, like the one
// Internet Download Manager shows. Registered as a content script ONLY after the user turned on
// video detection and granted the all-sites permission (see options + background). It reads no
// page data except the video's own address, and talks only to this extension's worker.
(function () {
  "use strict";
  if (self.__bystroOverlay) return;
  self.__bystroOverlay = true;

  const L = self.BystroLib;
  const MIN_W = 200;
  const MIN_H = 110;
  const HIDE_MS = 900;

  let host = null;
  let button = null;
  let current = null; // the <video> the button is attached to
  let overButton = false;
  let hideTimer = 0;
  let lastMove = 0;
  let resetTimer = 0;
  let busy = false;

  function build() {
    host = document.createElement("div");
    // Inline styles on the host only: everything else lives in the shadow root, so the page's
    // CSS cannot restyle (or detect) the button.
    host.style.cssText =
      "all:initial;position:fixed;top:0;left:0;width:0;height:0;z-index:2147483647;";
    const root = host.attachShadow({ mode: "closed" });
    const style = document.createElement("style");
    style.textContent =
      "button{all:initial;position:fixed;display:none;box-sizing:border-box;cursor:pointer;" +
      "font:600 12px/1 system-ui,sans-serif;color:#04251d;background:#00d4aa;padding:7px 11px;" +
      "border-radius:6px;box-shadow:0 2px 8px rgba(0,0,0,.45);white-space:nowrap}" +
      "button:hover{background:#27e8c4}button[disabled]{opacity:.75;cursor:default}";
    button = document.createElement("button");
    button.type = "button";
    button.textContent = "\u2B07 Download with Bystro";
    button.addEventListener("mouseenter", () => {
      overButton = true;
      clearTimeout(hideTimer);
    });
    button.addEventListener("mouseleave", () => {
      overButton = false;
      scheduleHide();
    });
    button.addEventListener("click", onClick, true);
    root.append(style, button);
    // Unit tests only (jsdom): the shadow root is closed, so they hand the test the button here.
    // A page cannot set this: content scripts run in an isolated JavaScript world.
    if (self.__bystroOverlayTest) self.__bystroOverlayTest.button = button;
    (document.fullscreenElement && !(document.fullscreenElement instanceof HTMLVideoElement)
      ? document.fullscreenElement
      : document.documentElement
    ).appendChild(host);
  }

  function videoAt(x, y) {
    const videos = document.querySelectorAll("video");
    for (let i = videos.length - 1; i >= 0; i--) {
      const r = videos[i].getBoundingClientRect();
      if (r.width < MIN_W || r.height < MIN_H) continue;
      if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) return videos[i];
    }
    return null;
  }

  function place(video) {
    const r = video.getBoundingClientRect();
    if (!host) build();
    button.style.display = "block";
    const w = button.offsetWidth || 170;
    button.style.left = Math.max(0, Math.min(r.right, innerWidth) - w - 10) + "px";
    button.style.top = Math.max(0, r.top) + 10 + "px";
  }

  function hide() {
    if (button && !busy) button.style.display = "none";
    current = null;
  }

  function scheduleHide() {
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => {
      if (!overButton) hide();
    }, HIDE_MS);
  }

  function onMove(e) {
    const now = Date.now();
    if (now - lastMove < 80) return;
    lastMove = now;
    const v = videoAt(e.clientX, e.clientY);
    if (v) {
      clearTimeout(hideTimer);
      current = v;
      place(v);
    } else if (current && !overButton) {
      scheduleHide();
    }
  }

  function flash(text) {
    button.textContent = text;
    clearTimeout(resetTimer);
    resetTimer = setTimeout(() => {
      busy = false;
      button.disabled = false;
      button.textContent = "\u2B07 Download with Bystro";
      if (!overButton) hide();
    }, 2600);
  }

  async function onClick(e) {
    e.preventDefault();
    e.stopPropagation();
    if (busy || !current) return;
    busy = true;
    button.disabled = true;
    button.textContent = "Sending\u2026";
    const mediaUrl = current.currentSrc || current.src || "";
    try {
      const r = await chrome.runtime.sendMessage({ type: "videoDownload", mediaUrl });
      flash(r && r.ok ? "Sent to Bystro \u2713" : (r && r.message) || "Could not send");
    } catch (err) {
      flash("Bystro extension unavailable");
    }
  }

  // Sites the user disabled for interception are left alone here too.
  chrome.storage.sync.get("disabledDomains").then((stored) => {
    if (L && L.isDomainDisabled(location.href, stored.disabledDomains)) return;
    document.addEventListener("pointermove", onMove, { capture: true, passive: true });
    addEventListener("scroll", hide, { capture: true, passive: true });
    addEventListener("resize", hide, { passive: true });
    document.addEventListener("fullscreenchange", () => {
      if (!host) return;
      const fs = document.fullscreenElement;
      (fs && !(fs instanceof HTMLVideoElement) ? fs : document.documentElement).appendChild(host);
    });
  });
})();
