// Advanced settings: defaults, persistence and syncing with the dialog controls.

import { els } from "./dom.js";
import { store } from "./storage.js";

export const DEFAULTS = {
  encoder: "libx264", preset: "ultrafast", gop: "1", passthrough: false, lowLatencyInput: true,
  steadyBitrate: true,
  mirror: false, drawMouse: true, audioKbps: "128", micGain: 100, previewOn: true,
  bgMode: "ambient", restorePrev: true,
};

export const settings = { ...DEFAULTS, ...store.get("settings", {}) };

const hasOption = (el, value) => [...(el.options || [])].some((o) => o.value === String(value));

export function applySettingsToUi() {
  for (const key of Object.keys(DEFAULTS)) {
    const el = els[key];
    if (!el) continue;
    if (el.type === "checkbox") el.checked = !!settings[key];
    else if (!el.options || hasOption(el, settings[key])) el.value = settings[key];
  }
  els.gainLabel.textContent = settings.micGain + "%";
}

export function readSettingsFromUi() {
  for (const key of Object.keys(DEFAULTS)) {
    const el = els[key];
    if (!el) continue;
    if (el.type === "checkbox") settings[key] = el.checked;
    else if (el.type === "range") settings[key] = Number(el.value);
    else settings[key] = el.value;
  }
  els.gainLabel.textContent = settings.micGain + "%";
  store.set("settings", settings);
}

export function resetSettings() {
  Object.assign(settings, DEFAULTS, { encoder: els.encoder.options[0]?.value || DEFAULTS.encoder });
  store.set("settings", settings);
  applySettingsToUi();
}
