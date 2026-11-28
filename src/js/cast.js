// Start / stop casting and react to backend status events.

import * as backend from "./backend.js";
import { saveLast } from "./devices.js";
import { els } from "./dom.js";
import { clearPreview } from "./preview.js";
import { readSettingsFromUi, settings } from "./settings.js";
import { selectedTarget, sourceValue, state } from "./state.js";
import { render, setStatus } from "./ui.js";

const LABELS = {
  connecting: "Connecting…",
  casting: "Casting live",
  stopped: "Stopped",
  disconnected: "Chromecast disconnected",
};

function buildRequest(target) {
  const [width, height] = els.res.value.split("x").map(Number);
  return {
    deviceIp: target.ip,
    devicePort: target.port,
    sourceKind: state.kind,
    sourceValue: sourceValue(),
    microphone: state.kind === "stream" ? null : els.mic.value || null,
    width,
    height,
    fps: Number(els.fps.value),
    bitrateKbps: Number(els.bitrate.value),
    opts: {
      encoder: settings.encoder,
      preset: settings.preset,
      gopSeconds: Number(settings.gop),
      audioKbps: Number(settings.audioKbps),
      micGain: settings.micGain / 100,
      mirror: settings.mirror,
      drawMouse: settings.drawMouse,
      preview: settings.previewOn,
      restorePrev: settings.restorePrev,
      passthrough: settings.passthrough,
      lowLatencyInput: settings.lowLatencyInput,
      steadyBitrate: settings.steadyBitrate,
    },
  };
}

export async function toggleCast() {
  state.busy = true;
  render();
  try {
    if (state.casting) {
      await backend.stopCast();
      state.casting = false;
    } else {
      readSettingsFromUi();
      setStatus(LABELS.connecting);
      await backend.startCast(buildRequest(selectedTarget()));
      state.casting = true;
      saveLast();
    }
  } catch (e) {
    setStatus(String(e), "error");
    state.casting = false;
    clearPreview();
  }
  state.busy = false;
  render();
}

/** Handle a status string pushed by the backend ("casting", "stopped", ...). */
export function onCastStatus(status) {
  if (status === "stopped" || status === "disconnected") {
    state.casting = false;
    clearPreview();
    render();
  }
  const kind = status === "casting" ? "ok" : status === "disconnected" ? "error" : "";
  setStatus(LABELS[status] || status, kind);
}
