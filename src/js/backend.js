// Typed-ish wrappers around the Tauri commands and events.

const { invoke } = window.__TAURI__.core;

export const { listen } = window.__TAURI__.event;

export const listCameras = () => invoke("list_cameras");
export const listWindows = () => invoke("list_windows");
export const listEncoders = () => invoke("list_encoders");
export const discoverDevices = () => invoke("discover_devices");
export const getVolume = (ip, port) => invoke("get_volume", { ip, port });
export const setVolume = (ip, port, level, muted) => invoke("set_volume", { ip, port, level, muted });
export const nowPlaying = (ip, port) => invoke("now_playing", { ip, port });
export const startCast = (req) => invoke("start_cast", { req });
export const stopCast = () => invoke("stop_cast");

export const setWindowFullscreen = (on) => window.__TAURI__.window.getCurrentWindow().setFullscreen(on);
