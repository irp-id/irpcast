//! Capture sources: device enumeration and ffmpeg input/filter arguments.

use crate::{CastRequest, Error, Result};
use serde::Serialize;
use std::process::{Command, Stdio};

/// Windows process flag: do not flash a console window for child processes.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize, Default)]
pub struct Devices {
    pub video: Vec<String>,
    pub audio: Vec<String>,
}

pub fn ffmpeg_cmd() -> Command {
    let mut c = Command::new("ffmpeg");
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

#[cfg(target_os = "windows")]
pub fn list() -> Result<Devices> {
    let out = ffmpeg_cmd()
        .args([
            "-hide_banner",
            "-list_devices",
            "true",
            "-f",
            "dshow",
            "-i",
            "dummy",
        ])
        .output()
        .map_err(Error::Ffmpeg)?;
    let text = String::from_utf8_lossy(&out.stderr);
    let mut d = Devices::default();
    for line in text.lines() {
        // ... "Integrated Camera" (video)
        let (Some(a), Some(b)) = (line.find('"'), line.rfind('"')) else {
            continue;
        };
        if b <= a {
            continue;
        }
        let name = line[a + 1..b].to_string();
        if line.contains("(video)") {
            d.video.push(name);
        } else if line.contains("(audio)") {
            d.audio.push(name);
        }
    }
    Ok(d)
}

#[cfg(target_os = "macos")]
pub fn list() -> Result<Devices> {
    let out = ffmpeg_cmd()
        .args([
            "-hide_banner",
            "-f",
            "avfoundation",
            "-list_devices",
            "true",
            "-i",
            "",
        ])
        .output()
        .map_err(Error::Ffmpeg)?;
    let text = String::from_utf8_lossy(&out.stderr);
    let mut d = Devices::default();
    let mut section = 0;
    for line in text.lines() {
        if line.contains("AVFoundation video devices") {
            section = 1;
        } else if line.contains("AVFoundation audio devices") {
            section = 2;
        } else if let Some(idx) = line.rfind("] [") {
            // "[AVFoundation indev @ 0x..] [0] FaceTime HD Camera"
            let rest = &line[idx + 3..];
            if let Some(close) = rest.find("] ") {
                let entry = format!("{}:{}", &rest[..close], &rest[close + 2..]);
                match section {
                    1 => d.video.push(entry),
                    2 => d.audio.push(entry),
                    _ => {}
                }
            }
        }
    }
    Ok(d)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn list() -> Result<Devices> {
    let mut d = Devices::default();
    if let Ok(rd) = std::fs::read_dir("/dev") {
        let mut v: Vec<String> = rd
            .flatten()
            .map(|e| e.path().to_string_lossy().to_string())
            .filter(|p| p.starts_with("/dev/video"))
            .collect();
        v.sort();
        d.video = v;
    }
    d.audio.push("default".into());
    Ok(d)
}

/// A capturable top-level window. The handle is a string so JavaScript never rounds it.
#[derive(Serialize, Debug, PartialEq)]
pub struct WindowInfo {
    pub handle: String,
    pub title: String,
}

/// PowerShell that prints "<handle>\t<title>" for every capturable window.
#[cfg(target_os = "windows")]
const LIST_WINDOWS_PS: &str = include_str!("list_windows.ps1");

/// Parse the lister's output, dropping our own window and the desktop shell.
#[cfg(any(target_os = "windows", test))]
fn parse_window_list(text: &str) -> Vec<WindowInfo> {
    let mut windows: Vec<WindowInfo> = text
        .lines()
        .filter_map(|line| {
            let (handle, title) = line.split_once('\t')?;
            let title = title.trim();
            let valid = handle.parse::<u64>().is_ok()
                && !title.is_empty()
                && title != "IRPcast"
                && title != "Program Manager";
            valid.then(|| WindowInfo {
                handle: handle.to_string(),
                title: title.to_string(),
            })
        })
        .collect();
    windows.sort_by_key(|w| w.title.to_lowercase());
    windows.dedup_by(|a, b| a.handle == b.handle);
    windows
}

/// Window capture uses ffmpeg's `gfxcapture` (Windows Graphics Capture), added in ffmpeg 8.
#[cfg(target_os = "windows")]
fn ensure_window_capture_supported() -> Result<()> {
    let out = ffmpeg_cmd()
        .args(["-hide_banner", "-h", "filter=gfxcapture"])
        .output()
        .map_err(Error::Ffmpeg)?;
    if String::from_utf8_lossy(&out.stdout).contains("gfxcapture AVOptions") {
        Ok(())
    } else {
        Err(Error::Unsupported(
            "Window capture needs ffmpeg 8 or newer. Update ffmpeg (winget upgrade Gyan.FFmpeg).",
        ))
    }
}

/// Open top-level windows that can be captured (Windows only for now).
pub fn list_windows() -> Result<Vec<WindowInfo>> {
    #[cfg(target_os = "windows")]
    {
        use base64::Engine;
        use std::os::windows::process::CommandExt;

        ensure_window_capture_supported()?;
        // -EncodedCommand takes UTF-16LE base64, which avoids any quoting problems.
        let utf16: Vec<u8> = LIST_WINDOWS_PS
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
        let out = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded])
            .creation_flags(CREATE_NO_WINDOW)
            .output()?;
        Ok(parse_window_list(&String::from_utf8_lossy(&out.stdout)))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(Error::Unsupported(
            "Window capture is only supported on Windows for now.",
        ))
    }
}

/// H.264 encoders that actually work on this machine (tested with a 1-frame encode).
pub fn list_encoders() -> Vec<String> {
    let cands = ["libx264", "h264_nvenc", "h264_qsv", "h264_amf"];
    let handles: Vec<_> = cands
        .iter()
        .map(|c| {
            let c = c.to_string();
            std::thread::spawn(move || {
                let ok = ffmpeg_cmd()
                    .args([
                        "-hide_banner",
                        "-loglevel",
                        "error",
                        "-f",
                        "lavfi",
                        "-i",
                        "color=c=black:s=640x360:r=1",
                        "-frames:v",
                        "1",
                        "-pix_fmt",
                        "yuv420p",
                        "-c:v",
                        &c,
                        "-f",
                        "null",
                        "-",
                    ])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                (c, ok)
            })
        })
        .collect();
    let mut v: Vec<String> = handles
        .into_iter()
        .filter_map(|h| h.join().ok())
        .filter(|(_, ok)| *ok)
        .map(|(c, _)| c)
        .collect();
    if v.is_empty() {
        v.push("libx264".into());
    }
    v
}

/// Convert string literals into owned ffmpeg arguments.
pub(crate) fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// Scaling / mirroring filters for the cast output (not used for passthrough).
pub fn video_filter_args(req: &CastRequest) -> Vec<String> {
    let (w, h) = (req.width, req.height);
    let mut f: Vec<String> = Vec::new();
    if req.opts.mirror {
        f.push("hflip".into());
    }
    // Camera is asked for the exact size; screens/streams are letterboxed into it.
    if req.source_kind != "camera" {
        f.push(format!(
            "scale={w}:{h}:force_original_aspect_ratio=decrease:flags=bicubic"
        ));
        f.push(format!("pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"));
    }
    f.push("format=yuv420p".into());
    vec!["-vf".into(), f.join(",")]
}

/// ffmpeg input arguments for the selected source.
pub fn input_args(req: &CastRequest) -> Vec<String> {
    let (w, h, fps) = (req.width, req.height, req.fps);
    let size = format!("{w}x{h}");
    let fps_s = fps.to_string();
    let mic = req.microphone.as_deref().filter(|m| !m.is_empty());
    let val = req.source_value.as_str();
    let mut a: Vec<String> = Vec::new();

    if req.source_kind == "stream" {
        // Network stream (e.g. Raspberry Pi): keep input buffering to a minimum.
        if req.opts.low_latency_input {
            a.extend(s(&[
                "-fflags",
                "nobuffer",
                "-flags",
                "low_delay",
                "-probesize",
                "500000",
                "-analyzeduration",
                "500000",
            ]));
        }
        let lower = val.to_ascii_lowercase();
        if lower.starts_with("rtsp://") || lower.starts_with("rtsps://") {
            a.extend(s(&["-rtsp_transport", "tcp"]));
        } else if lower.starts_with("tcp://") || lower.starts_with("udp://") {
            // Raw H.264 (e.g. `rpicam-vid --inline`) carries no timestamps.
            a.extend(s(&["-f", "h264", "-use_wallclock_as_timestamps", "1"]));
        }
        a.extend(["-i".into(), val.to_string()]);
        return a;
    }

    #[cfg(target_os = "windows")]
    {
        let draw = if req.opts.draw_mouse { "1" } else { "0" };
        match req.source_kind.as_str() {
            "desktop" => {
                a.extend(s(&[
                    "-f",
                    "gdigrab",
                    "-framerate",
                    &fps_s,
                    "-draw_mouse",
                    draw,
                    "-i",
                    "desktop",
                ]));
                if let Some(m) = mic {
                    a.extend(s(&["-f", "dshow", "-i"]));
                    a.push(format!("audio={m}"));
                }
            }
            "window" => {
                // gdigrab returns black for GPU-drawn windows (Chrome, VS Code, UWP apps), so
                // use Windows Graphics Capture. It only emits a frame when the window changes,
                // so `fps` repeats the last frame to keep a steady rate for the Chromecast.
                // The handle is parsed to a number so it can never alter the filter text.
                let hwnd: u64 = val.parse().unwrap_or(0);
                a.extend(s(&["-f", "lavfi", "-i"]));
                a.push(format!(
                    "gfxcapture=hwnd={hwnd}:max_framerate={fps}:capture_cursor={draw}\
                     :resize_mode=scale_aspect,hwdownload,format=bgra,fps={fps}"
                ));
                if let Some(m) = mic {
                    a.extend(s(&["-f", "dshow", "-i"]));
                    a.push(format!("audio={m}"));
                }
            }
            _ => {
                a.extend(s(&[
                    "-f",
                    "dshow",
                    "-rtbufsize",
                    "64M",
                    "-video_size",
                    &size,
                    "-framerate",
                    &fps_s,
                ]));
                let input = match mic {
                    Some(m) => format!("video={val}:audio={m}"),
                    None => format!("video={val}"),
                };
                a.extend(["-i".to_string(), input]);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let m = mic
            .map(|m| m.split(':').next().unwrap_or("0").to_string())
            .unwrap_or("none".into());
        let idx = if req.source_kind == "desktop" {
            list()
                .ok()
                .and_then(|d| d.video.into_iter().find(|v| v.contains("Capture screen")))
                .map(|v| v.split(':').next().unwrap_or("1").to_string())
                .unwrap_or("1".into())
        } else {
            val.split(':').next().unwrap_or("0").to_string()
        };
        a.extend(s(&["-f", "avfoundation", "-framerate", &fps_s]));
        if req.source_kind == "camera" {
            a.extend(s(&["-video_size", &size]));
        } else if req.opts.draw_mouse {
            a.extend(s(&["-capture_cursor", "1"]));
        }
        a.extend(["-i".to_string(), format!("{idx}:{m}")]);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if req.source_kind == "desktop" {
            let display = std::env::var("DISPLAY").unwrap_or(":0.0".into());
            a.extend(s(&[
                "-f",
                "x11grab",
                "-framerate",
                &fps_s,
                "-draw_mouse",
                if req.opts.draw_mouse { "1" } else { "0" },
                "-i",
            ]));
            a.push(display);
        } else {
            a.extend(s(&[
                "-f",
                "v4l2",
                "-video_size",
                &size,
                "-framerate",
                &fps_s,
                "-i",
            ]));
            a.push(val.to_string());
        }
        if let Some(m) = mic {
            a.extend(["-f".to_string(), "alsa".into(), "-i".into(), m.to_string()]);
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(args: &[String]) -> &str {
        assert_eq!(args[0], "-vf");
        &args[1]
    }

    #[test]
    fn camera_is_not_rescaled() {
        let a = video_filter_args(&CastRequest::sample("camera", "cam"));
        assert_eq!(filter(&a), "format=yuv420p");
    }

    #[test]
    fn screens_are_letterboxed_to_the_target_size() {
        let a = video_filter_args(&CastRequest::sample("desktop", ""));
        let f = filter(&a);
        assert!(f.contains("scale=1280:720:force_original_aspect_ratio=decrease"));
        assert!(f.contains("pad=1280:720:(ow-iw)/2:(oh-ih)/2"));
        assert!(f.ends_with("format=yuv420p"));
    }

    #[test]
    fn mirror_flips_first() {
        let mut r = CastRequest::sample("desktop", "");
        r.opts.mirror = true;
        assert!(filter(&video_filter_args(&r)).starts_with("hflip,"));
    }

    #[test]
    fn rtsp_streams_use_tcp_transport() {
        let a = input_args(&CastRequest::sample("stream", "rtsp://pi:8554/cam"));
        assert!(a.windows(2).any(|w| w == ["-rtsp_transport", "tcp"]));
        assert_eq!(a.last().map(String::as_str), Some("rtsp://pi:8554/cam"));
    }

    #[test]
    fn raw_tcp_streams_are_parsed_as_h264() {
        let a = input_args(&CastRequest::sample("stream", "tcp://pi:8888"));
        assert!(a.windows(2).any(|w| w == ["-f", "h264"]));
        assert!(a.contains(&"-use_wallclock_as_timestamps".to_string()));
    }

    #[test]
    fn low_latency_input_can_be_disabled() {
        let mut r = CastRequest::sample("stream", "http://pi/stream");
        assert!(input_args(&r).contains(&"nobuffer".to_string()));
        r.opts.low_latency_input = false;
        assert!(!input_args(&r).contains(&"nobuffer".to_string()));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_camera_uses_dshow_with_audio() {
        let mut r = CastRequest::sample("camera", "Integrated Camera");
        r.microphone = Some("Mic".into());
        let a = input_args(&r);
        assert!(a.windows(2).any(|w| w == ["-f", "dshow"]));
        assert_eq!(
            a.last().map(String::as_str),
            Some("video=Integrated Camera:audio=Mic")
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_window_capture_uses_graphics_capture_with_steady_fps() {
        let a = input_args(&CastRequest::sample("window", "4525910"));
        assert!(a.windows(2).any(|w| w == ["-f", "lavfi"]));
        let graph = a.last().unwrap();
        assert!(graph.starts_with("gfxcapture=hwnd=4525910:max_framerate=30"));
        assert!(graph.ends_with("hwdownload,format=bgra,fps=30"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn window_handle_cannot_inject_filter_text() {
        let a = input_args(&CastRequest::sample("window", "1,drawtext=x"));
        assert!(a.last().unwrap().starts_with("gfxcapture=hwnd=0:"));
    }

    #[test]
    fn window_list_is_parsed_sorted_and_filtered() {
        let text = "300\tZebra - Notepad\n\
                    100\tapple Chrome\n\
                    200\tIRPcast\n\
                    400\tProgram Manager\n\
                    abc\tBad handle\n\
                    500\t\n\
                    100\tapple Chrome\n";
        let list = parse_window_list(text);
        let titles: Vec<&str> = list.iter().map(|w| w.title.as_str()).collect();
        assert_eq!(titles, ["apple Chrome", "Zebra - Notepad"]);
        assert_eq!(list[0].handle, "100");
    }
}
