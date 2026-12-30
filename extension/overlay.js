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
  const SHOW_ON_PLAY_MS = 4000;
  const SVG_NS = "http://www.w3.org/2000/svg";
  // A bold arrow pointing down onto a line: "download". Built with DOM calls, not markup.
  function arrowIcon() {
    const svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("fill", "none");
    svg.setAttribute("stroke", "currentColor");
    svg.setAttribute("stroke-width", "2.6");
    svg.setAttribute("stroke-linecap", "round");
    svg.setAttribute("stroke-linejoin", "round");
    for (const d of ["M12 4v11", "M7 11l5 5 5-5", "M5 20h14"]) {
      const path = document.createElementNS(SVG_NS, "path");
      path.setAttribute("d", d);
      svg.appendChild(path);
    }
    return svg;
  }

  let host = null;
  let button = null;
  let label = null;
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
      "width:44px;height:44px;border-radius:50%;background:#00d4aa;color:#04251d;" +
      "box-shadow:0 2px 10px rgba(0,0,0,.5);align-items:center;justify-content:center}" +
      "button:hover{background:#27e8c4;transform:scale(1.08)}button[disabled]{opacity:.7;cursor:default}" +
      "button svg{width:24px;height:24px;display:block}" +
      "span{all:initial;position:fixed;display:none;font:600 12px/1 system-ui,sans-serif;" +
      "color:#04251d;background:#00d4aa;padding:7px 10px;border-radius:6px;white-space:nowrap;" +
      "box-shadow:0 2px 8px rgba(0,0,0,.45)}";
    button = document.createElement("button");
    button.type = "button";
    button.title = "Download with Bystro";
    button.setAttribute("aria-label", "Download with Bystro");
    button.appendChild(arrowIcon());
    label = document.createElement("span");
    label.setAttribute("role", "status");
    button.addEventListener("mouseenter", () => {
      overButton = true;
      clearTimeout(hideTimer);
    });
    button.addEventListener("mouseleave", () => {
      overButton = false;
      scheduleHide();
    });
    button.addEventListener("click", onClick, true);
    root.append(style, button, label);
    // Unit tests only (jsdom): the shadow root is closed, so they hand the test the button here.
    // A page cannot set this: content scripts run in an isolated JavaScript world.
    if (self.__bystroOverlayTest) Object.assign(self.__bystroOverlayTest, { button, label });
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
    button.style.display = "flex";
    const x = Math.max(0, Math.min(r.right, innerWidth) - 44 - 14);
    const y = Math.max(0, r.top) + 14;
    button.style.left = x + "px";
    button.style.top = y + "px";
    label.style.left = Math.max(0, x - 150) + "px"; // the note sits to the left of the circle
    label.style.top = y + 11 + "px";
  }

  function hide() {
    if (button && !busy) {
      button.style.display = "none";
      label.style.display = "none";
    }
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
    label.textContent = text;
    label.style.display = "block";
    clearTimeout(resetTimer);
    resetTimer = setTimeout(() => {
      busy = false;
      button.disabled = false;
      label.style.display = "none";
      if (!overButton) hide();
    }, 2600);
  }

  async function onClick(e) {
    e.preventDefault();
    e.stopPropagation();
    if (busy || !current) return;
    busy = true;
    button.disabled = true;
    flash("Sending\u2026");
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
    // IDM-style: when a big video starts playing, show the button for a few seconds by itself.
    document.addEventListener(
      "play",
      (e) => {
        const v = e.target;
        if (!(v instanceof HTMLVideoElement)) return;
        const r = v.getBoundingClientRect();
        if (r.width < MIN_W || r.height < MIN_H) return;
        current = v;
        place(v);
        clearTimeout(hideTimer);
        hideTimer = setTimeout(() => {
          if (!overButton) hide();
        }, SHOW_ON_PLAY_MS);
      },
      true
    );
    document.addEventListener("fullscreenchange", () => {
      if (!host) return;
      const fs = document.fullscreenElement;
      (fs && !(fs instanceof HTMLVideoElement) ? fs : document.documentElement).appendChild(host);
    });
  });
})();
