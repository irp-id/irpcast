// Chromecast discovery, remembered selections and TV volume.

import * as backend from "./backend.js";
import { els } from "./dom.js";
import { selectedTarget, state, targetKey } from "./state.js";
import { store } from "./storage.js";
import { fill, render, setStatus } from "./ui.js";

const REMEMBERED = ["device", "camera", "window", "mic", "res", "fps", "bitrate"];

export function saveLast() {
  const last = Object.fromEntries(REMEMBERED.map((id) => [id, els[id].value]));
  last.streamUrl = els.streamUrl.value;
  store.set("last", last);
}

function applyLast() {
  const last = store.get("last", null);
  if (!last) return;
  for (const id of REMEMBERED) {
    if ([...els[id].options].some((o) => o.value === last[id])) els[id].value = last[id];
  }
  if (last.streamUrl && !els.streamUrl.value) els.streamUrl.value = last.streamUrl;
}

export function updateDeviceInfo() {
  const t = selectedTarget();
  els.deviceInfo.textContent = t
    ? `${t.name} - ${t.model || "Chromecast"} - ${t.ip}:${t.port}`
    : "No device selected.";
}

export async function scan() {
  els.scan.disabled = true;
  setStatus("Scanning for Chromecasts…");
  try {
    state.targets = await backend.discoverDevices();
    fill(els.device, state.targets, (t) => [targetKey(t), `${t.name} (${t.model || t.ip})`]);
    const found = state.targets.length;
    setStatus(found ? `Found ${found} device(s)` : "No Chromecast found on this network", found ? "" : "error");
  } catch (e) {
    setStatus(String(e), "error");
  }
  applyLast();
  updateDeviceInfo();
  render();
}

/* ---- TV volume ---- */

let volumeTimer;

export function sendVolume() {
  clearTimeout(volumeTimer);
  volumeTimer = setTimeout(async () => {
    const t = selectedTarget();
    if (!t) return;
    try {
      await backend.setVolume(t.ip, t.port, Number(els.volume.value) / 100, els.muted.checked);
    } catch (e) {
      setStatus("Volume: " + e, "error");
    }
  }, 150);
}

export async function loadVolume() {
  updateDeviceInfo();
  const t = selectedTarget();
  if (!t) return;
  try {
    const v = await backend.getVolume(t.ip, t.port);
    els.volume.value = Math.round(v.level * 100);
    els.muted.checked = v.muted;
    els.volLabel.textContent = els.volume.value + "%";
  } catch {
    els.volLabel.textContent = "unavailable";
  }
}
