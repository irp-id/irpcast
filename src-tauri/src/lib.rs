mod camera;
mod cast;
mod discovery;
mod error;
mod nowplaying;
mod stream;

pub use error::{Error, Result};

use base64::Engine;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

#[derive(Default)]
struct AppState {
    session: Mutex<Option<cast::Session>>,
}

impl AppState {
    /// Take the active session out of the state (if any). Survives a poisoned lock.
    fn take_session(&self) -> Option<cast::Session> {
        self.session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    fn set_session(&self, session: cast::Session) {
        *self.session.lock().unwrap_or_else(PoisonError::into_inner) = Some(session);
    }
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
    pub passthrough: bool,
    pub low_latency_input: bool,
    /// Pad desktop/window casts to a constant bitrate so static screens don't stall the TV.
    pub steady_bitrate: bool,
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
            passthrough: false,
            low_latency_input: true,
            steady_bitrate: true,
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

#[cfg(test)]
impl CastRequest {
    /// A valid 720p30 request for unit tests.
    pub fn sample(kind: &str, value: &str) -> Self {
        Self {
            device_ip: "192.168.1.10".into(),
            device_port: 8009,
            source_kind: kind.into(),
            source_value: value.into(),
            microphone: None,
            width: 1280,
            height: 720,
            fps: 30,
            bitrate_kbps: 4000,
            opts: Opts::default(),
        }
    }
}

#[derive(Serialize)]
pub struct VolumeInfo {
    pub level: f32,
    pub muted: bool,
}

/// Run blocking work (ffmpeg, sockets) off the async runtime.
async fn blocking<T, F>(work: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| Error::Task(e.to_string()))?
}

#[tauri::command]
async fn list_cameras() -> Result<camera::Devices> {
    blocking(camera::list).await
}

#[tauri::command]
async fn list_windows() -> Result<Vec<camera::WindowInfo>> {
    blocking(camera::list_windows).await
}

#[tauri::command]
async fn list_encoders() -> Result<Vec<String>> {
    blocking(|| Ok(camera::list_encoders())).await
}

#[tauri::command]
async fn discover_devices() -> Result<Vec<discovery::CastTarget>> {
    blocking(|| discovery::discover(3000)).await
}

#[tauri::command]
async fn get_volume(ip: String, port: u16) -> Result<VolumeInfo> {
    blocking(move || cast::get_volume(&ip, port)).await
}

#[tauri::command]
async fn now_playing(ip: String, port: u16) -> Result<nowplaying::NowPlaying> {
    blocking(move || nowplaying::now_playing(&ip, port)).await
}

#[tauri::command]
async fn set_volume(ip: String, port: u16, level: f32, muted: bool) -> Result<()> {
    blocking(move || cast::set_volume(&ip, port, level, muted)).await
}

#[tauri::command]
async fn start_cast(app: AppHandle, state: State<'_, AppState>, req: CastRequest) -> Result<()> {
    // Tear down any previous session first.
    if let Some(old) = state.take_session() {
        old.stop();
    }
    let handle = app.clone();
    let preview_handle = app.clone();
    let preview: stream::PreviewFn = Arc::new(move |jpeg: Vec<u8>| {
        let b64 = base64::engine::general_purpose::STANDARD.encode(jpeg);
        let _ = preview_handle.emit("preview-frame", b64);
    });
    let session = blocking(move || {
        cast::Session::start(req, preview, move |status: &str| {
            let _ = handle.emit("cast-status", status.to_string());
        })
    })
    .await?;
    state.set_session(session);
    Ok(())
}

#[tauri::command]
async fn stop_cast(app: AppHandle, state: State<'_, AppState>) -> Result<()> {
    if let Some(s) = state.take_session() {
        blocking(move || {
            s.stop();
            Ok(())
        })
        .await?;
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
            now_playing,
            start_cast,
            stop_cast
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            // Closing the app must also end the cast: stop ffmpeg and the TV's receiver app.
            if let RunEvent::Exit = event
                && let Some(session) = app.state::<AppState>().take_session()
            {
                session.stop();
            }
        });
}
