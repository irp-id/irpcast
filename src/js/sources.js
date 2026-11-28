// Capture sources: camera / desktop / window / stream tabs and their device lists.

import * as backend from "./backend.js";
import { els, panes, tabs } from "./dom.js";
import { settings } from "./settings.js";
import { state } from "./state.js";
import { store } from "./storage.js";
import { fill, render, setStatus } from "./ui.js";

const ENCODER_NAMES = {
  libx264: "Software (x264) - works everywhere",
  h264_nvenc: "NVIDIA GPU (NVENC)",
  h264_qsv: "Intel GPU (Quick Sync)",
  h264_amf: "AMD GPU (AMF)",
};

export function setKind(kind) {
  state.kind = kind;
  tabs.forEach((t) => t.classList.toggle("active", t.dataset.kind === kind));
  panes.forEach((p) => (p.hidden = p.dataset.pane !== kind));
  if (kind === "window" && !els.window.options.length) loadWindows();
  store.set("kind", kind);
  render();
}

export async function loadCameras() {
  try {
    const devices = await backend.listCameras();
    fill(els.camera, devices.video);
    fill(els.mic, ["", ...devices.audio], (m) => [m, m || "None (video only)"]);
    if (!devices.video.length) setStatus("No camera found", "error");
  } catch (e) {
    setStatus(String(e), "error");
  }
  render();
}

export async function loadWindows() {
  const previous = els.window.value;
  try {
    // Each entry is { handle, title }; the handle identifies the window for capture.
    const windows = await backend.listWindows();
    fill(els.window, windows, (w) => [w.handle, w.title]);
    if (windows.some((w) => w.handle === previous)) els.window.value = previous;
  } catch (e) {
    setStatus(String(e), "error");
  }
  render();
}

export async function loadEncoders() {
  let available = ["libx264"];
  try {
    available = await backend.listEncoders();
  } catch {
    /* fall back to software */
  }
  fill(els.encoder, available, (e) => [e, ENCODER_NAMES[e] || e]);
  settings.encoder = available.includes(settings.encoder) ? settings.encoder : available[0];
  els.encoder.value = settings.encoder;
}
