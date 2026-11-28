// Status line, select helpers and the central render() that syncs controls with state.

import { els, tabs } from "./dom.js";
import { canStart, selectedTarget, state } from "./state.js";

export function setStatus(text, kind = "") {
  els.status.textContent = text;
  els.status.className = "status " + kind;
}

export function fill(select, items, mapper = (x) => [x, x]) {
  select.innerHTML = "";
  for (const item of items) {
    const [value, label] = mapper(item);
    select.add(new Option(label, value));
  }
}

const LOCKABLE = ["device", "scan", "camera", "window", "refreshWindows", "streamUrl", "mic", "res", "fps", "bitrate"];

export function render() {
  const { casting, busy, kind } = state;
  els.toggle.textContent = casting ? "Stop casting" : "Start casting";
  els.toggle.classList.toggle("danger", casting);
  els.toggle.disabled = busy || (!casting && !canStart());

  const lock = casting || busy;
  for (const id of LOCKABLE) els[id].disabled = lock;
  for (const tab of tabs) tab.disabled = lock;
  // Advanced settings lock while casting; live ones (volume/mute/background) stay usable.
  for (const control of els.settings.querySelectorAll("input,select")) {
    if (!control.hasAttribute("data-live")) control.disabled = lock;
  }
  els.resetSettings.disabled = lock;

  els.micRow.hidden = kind === "stream";
  const hasTarget = !!selectedTarget();
  els.volume.disabled = !hasTarget;
  els.muted.disabled = !hasTarget;
}
