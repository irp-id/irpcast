// All DOM lookups in one place.

const IDS = [
  "device", "scan", "camera", "window", "refreshWindows", "streamUrl", "mic", "micRow",
  "res", "fps", "bitrate", "toggle", "preview", "previewHint", "status", "stage", "fs",
  "openSettings", "settings", "encoder", "preset", "gop", "passthrough", "lowLatencyInput", "steadyBitrate",
  "mirror", "drawMouse", "audioKbps", "micGain", "previewOn", "bgMode", "bgImg",
  "volume", "muted", "volLabel", "gainLabel", "deviceInfo", "resetSettings",
  "npCheck", "npBody", "npCopy",
];

export const els = Object.fromEntries(IDS.map((id) => [id, document.getElementById(id)]));
export const tabs = [...document.querySelectorAll(".tab")];
export const panes = [...document.querySelectorAll(".pane")];
