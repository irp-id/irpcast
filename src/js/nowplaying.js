// "On the TV" panel: shows what the selected Chromecast is playing.

import * as backend from "./backend.js";
import { els } from "./dom.js";
import { selectedTarget } from "./state.js";

let copyText = "";

function formatTime(seconds) {
  if (seconds == null || !Number.isFinite(seconds)) return "";
  const s = Math.max(0, Math.round(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const minutes = String(m).padStart(h ? 2 : 1, "0");
  return `${h ? h + ":" : ""}${minutes}:${String(s % 60).padStart(2, "0")}`;
}

function line(label, value) {
  const row = document.createElement("div");
  const name = document.createElement("span");
  name.className = "np-label";
  name.textContent = label + ": ";
  // textContent only: titles and ids come from the TV's app, so never treat them as HTML.
  row.append(name, document.createTextNode(value));
  return row;
}

function progress(info) {
  const state = info.playerState ? info.playerState[0].toUpperCase() + info.playerState.slice(1) : "";
  const at = formatTime(info.currentTime);
  const total = formatTime(info.duration);
  const time = at && total ? `${at} / ${total}` : at;
  return [state, time].filter(Boolean).join(" - ");
}

function render(info) {
  const lines = [];
  if (info.idle) {
    lines.push(line("Status", "Nothing is playing (the TV is on its home screen)."));
  } else {
    lines.push(line("App", info.appName || info.appId || "Unknown"));
    if (info.statusText) lines.push(line("Status", info.statusText));
    if (info.title) lines.push(line("Title", info.title));
    const prog = progress(info);
    if (prog) lines.push(line("Playback", prog));
    if (info.url) lines.push(line("Link", info.url));
    else if (info.contentId) lines.push(line("Media id", info.contentId));
    if (!info.title && !info.contentId) {
      lines.push(line("Note", "This app does not share what it is playing."));
    }
  }
  els.npBody.replaceChildren(...lines);
  copyText = info.url || info.contentId || "";
  els.npCopy.hidden = !copyText;
}

export async function checkNowPlaying() {
  const target = selectedTarget();
  if (!target) {
    els.npBody.textContent = "Select a Chromecast first.";
    return;
  }
  els.npCheck.disabled = true;
  els.npBody.textContent = "Asking the TV…";
  els.npCopy.hidden = true;
  try {
    render(await backend.nowPlaying(target.ip, target.port));
  } catch (e) {
    els.npBody.textContent = String(e);
  }
  els.npCheck.disabled = false;
}

export async function copyLink() {
  if (!copyText) return;
  try {
    await navigator.clipboard.writeText(copyText);
    els.npCopy.textContent = "Copied";
  } catch {
    els.npCopy.textContent = "Copy failed";
  }
  setTimeout(() => (els.npCopy.textContent = "Copy link"), 1500);
}
