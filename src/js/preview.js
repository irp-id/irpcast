// Live preview image and the optional full-window camera background.

import { els } from "./dom.js";
import { settings } from "./settings.js";
import { state } from "./state.js";

export function applyBackdrop() {
  const on = state.hasFrame && settings.bgMode !== "off";
  document.body.classList.toggle("bg-live", on);
  document.body.dataset.bg = settings.bgMode;
  if (!on) els.bgImg.removeAttribute("src");
}

/** Re-apply the background after the mode changed (also while casting). */
export function refreshBackdrop() {
  if (state.hasFrame && settings.bgMode !== "off" && els.preview.src) els.bgImg.src = els.preview.src;
  applyBackdrop();
}

export function showFrame(base64Jpeg) {
  const src = "data:image/jpeg;base64," + base64Jpeg;
  els.preview.src = src;
  els.preview.hidden = false;
  els.previewHint.hidden = true;
  state.hasFrame = true;
  if (settings.bgMode !== "off") els.bgImg.src = src;
  applyBackdrop();
}

export function clearPreview() {
  els.preview.hidden = true;
  els.preview.removeAttribute("src");
  els.previewHint.hidden = false;
  state.hasFrame = false;
  applyBackdrop();
}
