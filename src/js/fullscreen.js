// Full-screen preview (the window itself goes full screen too).

import { setWindowFullscreen } from "./backend.js";
import { els } from "./dom.js";

let active = false;

export async function setFullscreen(on) {
  active = on;
  els.stage.classList.toggle("fullscreen", on);
  document.body.style.overflow = on ? "hidden" : "";
  try {
    await setWindowFullscreen(on);
  } catch {
    /* the CSS overlay still works if the window call is refused */
  }
}

export const toggleFullscreen = () => setFullscreen(!active);
export const isFullscreen = () => active;
