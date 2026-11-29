// Entry point: wires the DOM events to the feature modules and starts the app.

import { listen } from "./js/backend.js";
import { onCastStatus, toggleCast } from "./js/cast.js";
import { loadVolume, scan, sendVolume, updateDeviceInfo } from "./js/devices.js";
import { els, tabs } from "./js/dom.js";
import { isFullscreen, setFullscreen, toggleFullscreen } from "./js/fullscreen.js";
import { checkNowPlaying, copyLink } from "./js/nowplaying.js";
import { clearPreview, refreshBackdrop, showFrame } from "./js/preview.js";
import { DEFAULTS, applySettingsToUi, readSettingsFromUi, resetSettings } from "./js/settings.js";
import { loadCameras, loadEncoders, loadWindows, setKind } from "./js/sources.js";
import { store } from "./js/storage.js";
import { render } from "./js/ui.js";

const isTyping = (e) => /^(SELECT|INPUT|TEXTAREA)$/.test(e.target.tagName);

function bindEvents() {
  els.toggle.addEventListener("click", toggleCast);
  els.npCheck.addEventListener("click", checkNowPlaying);
  els.npCopy.addEventListener("click", copyLink);
  els.scan.addEventListener("click", scan);
  els.refreshWindows.addEventListener("click", loadWindows);
  els.device.addEventListener("change", () => {
    updateDeviceInfo();
    render();
  });
  els.streamUrl.addEventListener("input", render);
  for (const id of ["camera", "window"]) els[id].addEventListener("change", render);
  tabs.forEach((t) => t.addEventListener("click", () => setKind(t.dataset.kind)));

  // Settings dialog
  els.openSettings.addEventListener("click", () => {
    els.settings.showModal();
    loadVolume();
  });
  els.settings.addEventListener("click", (e) => {
    if (e.target === els.settings) els.settings.close();
  });
  for (const key of Object.keys(DEFAULTS)) els[key]?.addEventListener("input", readSettingsFromUi);
  els.bgMode.addEventListener("input", refreshBackdrop);
  els.volume.addEventListener("input", () => {
    els.volLabel.textContent = els.volume.value + "%";
    sendVolume();
  });
  els.muted.addEventListener("change", sendVolume);
  els.resetSettings.addEventListener("click", resetSettings);

  // Full screen
  els.fs.addEventListener("click", (e) => {
    e.stopPropagation();
    toggleFullscreen();
  });
  els.stage.addEventListener("dblclick", toggleFullscreen);
  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && isFullscreen()) setFullscreen(false);
    else if (e.key.toLowerCase() === "f" && !isTyping(e)) toggleFullscreen();
  });

  // Backend events
  listen("preview-frame", (ev) => showFrame(ev.payload));
  listen("cast-status", (ev) => onCastStatus(ev.payload));
}

function init() {
  bindEvents();
  applySettingsToUi();
  setKind(store.get("kind", "camera"));
  loadEncoders().then(applySettingsToUi);
  loadCameras().then(scan);
  clearPreview();
}

init();
