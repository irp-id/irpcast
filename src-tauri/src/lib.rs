mod camera;
mod cast;
mod discovery;
mod stream;

use base64::Engine;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};

#[derive(Default)]
struct AppState {
    session: Mutex<Option<cast::Session>>,
}

/// Advanced settings (all optional on the wire; defaults below).
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Opts {
    pub encoder: String,
    pub preset: String,
    pub gop_seconds: f32,
    pub audio_kbps: u32,
    pub mic_gain: f32,
    pub mirror: bool,
    pub draw_mouse: bool,
    pub preview: bool,
    pub restore_prev: bool,
    pub passthrough: bool,
    pub low_latency_input: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            encoder: "libx264".into(),
            preset: "ultrafast".into(),
            gop_seconds: 1.0,
            audio_kbps: 128,
            mic_gain: 1.0,
            mirror: false,
            draw_mouse: true,
            preview: true,
            restore_prev: true,
            passthrough: false,
            low_latency_input: true,
        }
    }
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CastRequest {
    pub device_ip: String,
    pub device_port: u16,
    /// "camera" | "desktop" | "window" | "stream"
    pub source_kind: String,
    /// camera name, window title or stream URL (unused for desktop)
    pub source_value: String,
    pub microphone: Option<String>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    #[serde(default)]
    pub opts: Opts,
}

#[derive(Serialize)]
pub struct VolumeInfo {
    pub level: f32,
    pub muted: bool,
}

#[tauri::command]
async fn list_cameras() -> Result<camera::Devices, String> {
    tauri::async_runtime::spawn_blocking(camera::list)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_windows() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(camera::list_windows)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_encoders() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(camera::list_encoders)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn discover_devices() -> Result<Vec<discovery::CastTarget>, String> {
    tauri::async_runtime::spawn_blocking(|| discovery::discover(3000))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_volume(ip: String, port: u16) -> Result<VolumeInfo, String> {
    tauri::async_runtime::spawn_blocking(move || cast::get_volume(&ip, port))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_volume(ip: String, port: u16, level: f32, muted: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || cast::set_volume(&ip, port, level, muted))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn start_cast(
    app: AppHandle,
    state: State<'_, AppState>,
    req: CastRequest,
) -> Result<(), String> {
    // Tear down any previous session first.
    let old = state.session.lock().unwrap().take();
    if let Some(old) = old {
        old.stop();
    }
    let handle = app.clone();
    let preview_handle = app.clone();
    let preview: stream::PreviewFn = Arc::new(move |jpeg: Vec<u8>| {
        let b64 = base64::engine::general_purpose::STANDARD.encode(jpeg);
        let _ = preview_handle.emit("preview-frame", b64);
    });
    let session = tauri::async_runtime::spawn_blocking(move || {
        cast::Session::start(req, preview, move |status: &str| {
            let _ = handle.emit("cast-status", status.to_string());
        })
    })
    .await
    .map_err(|e| e.to_string())??;
    *state.session.lock().unwrap() = Some(session);
    Ok(())
}

#[tauri::command]
async fn stop_cast(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let session = state.session.lock().unwrap().take();
    if let Some(s) = session {
        tauri::async_runtime::spawn_blocking(move || s.stop())
            .await
            .map_err(|e| e.to_string())?;
    }
    let _ = app.emit("cast-status", "stopped");
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            list_cameras,
            list_windows,
            list_encoders,
            discover_devices,
            get_volume,
            set_volume,
            start_cast,
            stop_cast
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
