// Shared mutable UI state and values derived from it.

import { els } from "./dom.js";

export const state = {
  targets: [],     // discovered Chromecasts
  casting: false,
  busy: false,     // a start/stop is in flight
  kind: "camera",  // camera | desktop | window | stream
  hasFrame: false, // a preview frame has been received
};

export const targetKey = (t) => t.id || t.ip;

export function selectedTarget() {
  return state.targets.find((t) => targetKey(t) === els.device.value);
}

export function sourceValue() {
  switch (state.kind) {
    case "camera": return els.camera.value;
    case "window": return els.window.value;
    case "stream": return els.streamUrl.value.trim();
    default: return "desktop";
  }
}

export function canStart() {
  return state.targets.length > 0 && (state.kind === "desktop" || !!sourceValue());
}
