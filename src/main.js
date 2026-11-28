const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const IDS = [
  "device", "scan", "camera", "window", "refreshWindows", "streamUrl", "mic", "micRow", "res", "fps", "bitrate",
  "toggle", "preview", "previewHint", "status", "stage", "fs", "openSettings", "settings",
  "encoder", "preset", "gop", "passthrough", "lowLatencyInput", "mirror", "drawMouse", "audioKbps", "micGain",
  "previewOn", "bgMode", "bgImg", "restorePrev", "volume", "muted", "volLabel", "gainLabel", "deviceInfo", "resetSettings",
];
const els = Object.fromEntries(IDS.map((id) => [id, $(id)]));
const tabs = [...document.querySelectorAll(".tab")];
const panes = [...document.querySelectorAll(".pane")];

let targets = [];
let casting = false;
let busy = false;
let kind = "camera";

const LABELS = {
  connecting: "Connecting…", casting: "Casting live", stopped: "Stopped",
  disconnected: "Chromecast disconnected",
};
const ENCODER_NAMES = {
  libx264: "Software (x264) - works everywhere",
  h264_nvenc: "NVIDIA GPU (NVENC)",
  h264_qsv: "Intel GPU (Quick Sync)",
  h264_amf: "AMD GPU (AMF)",
};

/* ---------- settings (persisted) ---------- */
const DEFAULTS = {
  encoder: "libx264", preset: "ultrafast", gop: "1", passthrough: false, lowLatencyInput: true,
  mirror: false, drawMouse: true, audioKbps: "128", micGain: 100, previewOn: true, bgMode: "ambient", restorePrev: true,
};
const store = {
  get(k, d) { try { const v = localStorage.getItem(k); return v ? JSON.parse(v) : d; } catch { return d; } },
  set(k, v) { try { localStorage.setItem(k, JSON.stringify(v)); } catch {} },
};
let settings = { ...DEFAULTS, ...store.get("settings", {}) };

function applySettingsToUi() {
  for (const k of Object.keys(DEFAULTS)) {
    const el = els[k];
    if (!el) continue;
    if (el.type === "checkbox") el.checked = !!settings[k];
    else if (![...(el.options || [])].length || [...el.options].some((o) => o.value === String(settings[k]))) el.value = settings[k];
  }
  els.gainLabel.textContent = settings.micGain + "%";
}
function readSettingsFromUi() {
  for (const k of Object.keys(DEFAULTS)) {
    const el = els[k];
    if (!el) continue;
    settings[k] = el.type === "checkbox" ? el.checked : el.type === "range" ? Number(el.value) : el.value;
  }
  els.gainLabel.textContent = settings.micGain + "%";
  store.set("settings", settings);
}

/* ---------- helpers ---------- */
function setStatus(text, k = "") {
  els.status.textContent = text;
  els.status.className = "status " + k;
}

function fill(select, items, mapper = (x) => [x, x]) {
  select.innerHTML = "";
  for (const item of items) {
    const [value, label] = mapper(item);
    select.add(new Option(label, value));
  }
}

function selectedTarget() {
  return targets.find((x) => (x.id || x.ip) === els.device.value);
}

function sourceValue() {
  if (kind === "camera") return els.camera.value;
  if (kind === "window") return els.window.value;
  if (kind === "stream") return els.streamUrl.value.trim();
  return "desktop";
}

function canStart() {
  if (!targets.length) return false;
  return kind === "desktop" || !!sourceValue();
}

function render() {
  els.toggle.textContent = casting ? "Stop casting" : "Start casting";
  els.toggle.classList.toggle("danger", casting);
  els.toggle.disabled = busy || (!casting && !canStart());
  const lock = casting || busy;
  for (const e of [els.device, els.scan, els.camera, els.window, els.refreshWindows, els.streamUrl, els.mic, els.res, els.fps, els.bitrate]) e.disabled = lock;
  for (const t of tabs) t.disabled = lock;
  // Advanced settings are locked while casting; live ones (volume/mute) stay usable.
  for (const e of els.settings.querySelectorAll("input,select")) {
    if (!e.hasAttribute("data-live")) e.disabled = lock;
  }
  els.resetSettings.disabled = lock;
  els.micRow.hidden = kind === "stream";
  els.volume.disabled = !selectedTarget();
  els.muted.disabled = !selectedTarget();
}

function setKind(k) {
  kind = k;
  tabs.forEach((t) => t.classList.toggle("active", t.dataset.kind === k));
  panes.forEach((p) => (p.hidden = p.dataset.pane !== k));
  if (k === "window" && !els.window.options.length) loadWindows();
  store.set("kind", k);
  render();
}

/* ---------- loading lists ---------- */
async function scan() {
  els.scan.disabled = true;
  setStatus("Scanning for Chromecasts…");
  try {
    targets = await invoke("discover_devices");
    fill(els.device, targets, (t) => [t.id || t.ip, `${t.name} (${t.model || t.ip})`]);
    setStatus(targets.length ? `Found ${targets.length} device(s)` : "No Chromecast found on this network", targets.length ? "" : "error");
  } catch (e) { setStatus(String(e), "error"); }
  applyLast();
  updateDeviceInfo();
  render();
}

async function loadCameras() {
  try {
    const d = await invoke("list_cameras");
    fill(els.camera, d.video);
    fill(els.mic, ["", ...d.audio], (m) => [m, m || "None (video only)"]);
    if (!d.video.length) setStatus("No camera found", "error");
  } catch (e) { setStatus(String(e), "error"); }
  render();
}

async function loadWindows() {
  const keep = els.window.value;
  try {
    const list = await invoke("list_windows");
    fill(els.window, list);
    if (list.includes(keep)) els.window.value = keep;
  } catch (e) { setStatus(String(e), "error"); }
  render();
}

async function loadEncoders() {
  let list = ["libx264"];
  try { list = await invoke("list_encoders"); } catch {}
  fill(els.encoder, list, (e) => [e, ENCODER_NAMES[e] || e]);
  if (list.includes(settings.encoder)) els.encoder.value = settings.encoder;
  else { settings.encoder = list[0]; els.encoder.value = list[0]; }
}

/* ---------- casting ---------- */
async function toggle() {
  busy = true; render();
  try {
    if (casting) {
      await invoke("stop_cast");
      casting = false;
    } else {
      const t = selectedTarget();
      const [w, h] = els.res.value.split("x").map(Number);
      readSettingsFromUi();
      setStatus(LABELS.connecting);
      await invoke("start_cast", {
        req: {
          deviceIp: t.ip, devicePort: t.port,
          sourceKind: kind, sourceValue: sourceValue(),
          microphone: kind === "stream" ? null : els.mic.value || null,
          width: w, height: h, fps: Number(els.fps.value), bitrateKbps: Number(els.bitrate.value),
          opts: {
            encoder: settings.encoder, preset: settings.preset, gopSeconds: Number(settings.gop),
            audioKbps: Number(settings.audioKbps), micGain: settings.micGain / 100,
            mirror: settings.mirror, drawMouse: settings.drawMouse, preview: settings.previewOn,
            restorePrev: settings.restorePrev, passthrough: settings.passthrough,
            lowLatencyInput: settings.lowLatencyInput,
          },
        },
      });
      casting = true;
      saveLast();
    }
  } catch (e) { setStatus(String(e), "error"); casting = false; clearPreview(); }
  busy = false; render();
}

/* ---------- remember last selections ---------- */
const FIELDS = ["device", "camera", "window", "mic", "res", "fps", "bitrate"];
function saveLast() {
  const v = Object.fromEntries(FIELDS.map((f) => [f, els[f].value]));
  v.streamUrl = els.streamUrl.value;
  store.set("last", v);
}
function applyLast() {
  const last = store.get("last", null);
  if (!last) return;
  for (const f of FIELDS) {
    if ([...els[f].options].some((o) => o.value === last[f])) els[f].value = last[f];
  }
  if (last.streamUrl && !els.streamUrl.value) els.streamUrl.value = last.streamUrl;
}

/* ---------- Chromecast volume ---------- */
let volTimer;
function sendVolume() {
  clearTimeout(volTimer);
  volTimer = setTimeout(async () => {
    const t = selectedTarget();
    if (!t) return;
    try { await invoke("set_volume", { ip: t.ip, port: t.port, level: Number(els.volume.value) / 100, muted: els.muted.checked }); }
    catch (e) { setStatus("Volume: " + e, "error"); }
  }, 150);
}
function updateDeviceInfo() {
  const t = selectedTarget();
  els.deviceInfo.textContent = t ? `${t.name} - ${t.model || "Chromecast"} - ${t.ip}:${t.port}` : "No device selected.";
}
async function loadVolume() {
  const t = selectedTarget();
  updateDeviceInfo();
  if (!t) return;
  try {
    const v = await invoke("get_volume", { ip: t.ip, port: t.port });
    els.volume.value = Math.round(v.level * 100);
    els.muted.checked = v.muted;
    els.volLabel.textContent = els.volume.value + "%";
  } catch { els.volLabel.textContent = "unavailable"; }
}

/* ---------- full screen ---------- */
let isFs = false;
async function setFullscreen(on) {
  isFs = on;
  els.stage.classList.toggle("fullscreen", on);
  document.body.style.overflow = on ? "hidden" : "";
  try { await window.__TAURI__.window.getCurrentWindow().setFullscreen(on); } catch {}
}

/* ---------- events ---------- */
els.toggle.addEventListener("click", toggle);
els.scan.addEventListener("click", scan);
els.refreshWindows.addEventListener("click", loadWindows);
els.device.addEventListener("change", () => { updateDeviceInfo(); render(); });
els.streamUrl.addEventListener("input", render);
els.camera.addEventListener("change", render);
els.window.addEventListener("change", render);
tabs.forEach((t) => t.addEventListener("click", () => setKind(t.dataset.kind)));

els.openSettings.addEventListener("click", () => { els.settings.showModal(); loadVolume(); });
els.settings.addEventListener("click", (e) => { if (e.target === els.settings) els.settings.close(); });
for (const k of Object.keys(DEFAULTS)) els[k]?.addEventListener("input", readSettingsFromUi);
els.volume.addEventListener("input", () => { els.volLabel.textContent = els.volume.value + "%"; sendVolume(); });
els.muted.addEventListener("change", sendVolume);
els.resetSettings.addEventListener("click", () => {
  settings = { ...DEFAULTS, encoder: els.encoder.options[0]?.value || "libx264" };
  store.set("settings", settings);
  applySettingsToUi();
});

els.fs.addEventListener("click", (e) => { e.stopPropagation(); setFullscreen(!isFs); });
els.stage.addEventListener("dblclick", () => setFullscreen(!isFs));
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && isFs) setFullscreen(false);
  else if ((e.key === "f" || e.key === "F") && !/^(SELECT|INPUT|TEXTAREA)$/.test(e.target.tagName)) setFullscreen(!isFs);
});

let hasFrame = false;
function applyBackdrop() {
  const on = hasFrame && settings.bgMode !== "off";
  document.body.classList.toggle("bg-live", on);
  document.body.dataset.bg = settings.bgMode;
  if (!on) els.bgImg.removeAttribute("src");
}
els.bgMode.addEventListener("input", () => {
  // Re-apply from the current frame when switching modes while casting.
  if (hasFrame && settings.bgMode !== "off" && els.preview.src) els.bgImg.src = els.preview.src;
  applyBackdrop();
});

listen("preview-frame", (ev) => {
  const src = "data:image/jpeg;base64," + ev.payload;
  els.preview.src = src;
  els.preview.hidden = false;
  els.previewHint.hidden = true;
  hasFrame = true;
  if (settings.bgMode !== "off") els.bgImg.src = src;
  applyBackdrop();
});

function clearPreview() {
  els.preview.hidden = true;
  els.preview.removeAttribute("src");
  els.previewHint.hidden = false;
  hasFrame = false;
  applyBackdrop();
}

listen("cast-status", (ev) => {
  const s = ev.payload;
  if (s === "stopped" || s === "disconnected") { casting = false; clearPreview(); render(); }
  setStatus(LABELS[s] || s, s === "casting" ? "ok" : s === "disconnected" ? "error" : "");
});

/* ---------- init ---------- */
applySettingsToUi();
setKind(store.get("kind", "camera"));
loadEncoders().then(applySettingsToUi);
loadCameras().then(scan);
