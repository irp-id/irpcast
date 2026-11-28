//! Capture sources: device enumeration and ffmpeg input/filter arguments.

use crate::CastRequest;
use serde::Serialize;
use std::process::{Command, Stdio};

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
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

#[cfg(target_os = "windows")]
pub fn list() -> Result<Devices, String> {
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
        .map_err(|e| format!("ffmpeg not found ({e}). Install ffmpeg and add it to PATH."))?;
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
pub fn list() -> Result<Devices, String> {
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
        .map_err(|e| format!("ffmpeg not found ({e}). Install with `brew install ffmpeg`."))?;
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
pub fn list() -> Result<Devices, String> {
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

/// Titles of open top-level windows that can be captured (Windows only for now).
pub fn list_windows() -> Result<Vec<String>, String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let out = Command::new("powershell")
            .args([
                "-NoProfile", "-NonInteractive", "-Command",
                "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Process | Where-Object { $_.MainWindowTitle } | Select-Object -ExpandProperty MainWindowTitle",
            ])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| e.to_string())?;
        let mut v: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty() && l != "IRPcast")
            .collect();
        v.sort();
        v.dedup();
        Ok(v)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Window capture is only supported on Windows for now.".into())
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
            "desktop" | "window" => {
                a.extend(s(&[
                    "-f",
                    "gdigrab",
                    "-framerate",
                    &fps_s,
                    "-draw_mouse",
                    draw,
                ]));
                let input = if req.source_kind == "window" {
                    format!("title={val}")
                } else {
                    "desktop".to_string()
                };
                a.extend(["-i".to_string(), input]);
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
    fn windows_window_capture_targets_the_title() {
        let a = input_args(&CastRequest::sample("window", "Notepad"));
        assert!(a.windows(2).any(|w| w == ["-f", "gdigrab"]));
        assert_eq!(a.last().map(String::as_str), Some("title=Notepad"));
    }
}
