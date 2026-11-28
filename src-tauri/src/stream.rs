//! Local HTTP server: every GET spawns ffmpeg and pipes live fragmented MP4 to the client.

use crate::camera::{ffmpeg_cmd, input_args, s};
use crate::{CastRequest, Error, Result};
use std::io::{self, Read, Write};
use std::net::TcpListener;
use std::process::{Child, Stdio};
use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError,
    atomic::{AtomicBool, Ordering},
};
use std::thread;
use tiny_http::{Header, Method, Response, Server, StatusCode};

pub type PreviewFn = Arc<dyn Fn(Vec<u8>) + Send + Sync>;

pub struct StreamServer {
    pub port: u16,
    stop: Arc<AtomicBool>,
    server: Arc<Server>,
    children: Arc<Mutex<Vec<Child>>>,
}

fn encoder_args(req: &CastRequest, has_audio: bool) -> Vec<String> {
    let o = &req.opts;
    let br = req.bitrate_kbps;
    let mut a: Vec<String> = Vec::new();

    if o.passthrough && req.source_kind == "stream" {
        // Source is already H.264: no re-encode, lowest latency and CPU.
        a.extend(s(&["-c:v", "copy"]));
    } else {
        a.extend(crate::camera::video_filter_args(req));
        match o.encoder.as_str() {
            "h264_nvenc" => a.extend(s(&[
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p1",
                "-tune",
                "ll",
                "-rc",
                "cbr",
                "-zerolatency",
                "1",
            ])),
            "h264_qsv" => a.extend(s(&[
                "-c:v",
                "h264_qsv",
                "-preset",
                "veryfast",
                "-look_ahead",
                "0",
            ])),
            "h264_amf" => a.extend(s(&[
                "-c:v",
                "h264_amf",
                "-usage",
                "ultralowlatency",
                "-rc",
                "cbr",
            ])),
            _ => {
                a.extend(s(&[
                    "-c:v",
                    "libx264",
                    "-preset",
                    &o.preset,
                    "-tune",
                    "zerolatency",
                ]));
                if o.steady_bitrate && matches!(req.source_kind.as_str(), "desktop" | "window") {
                    // A mostly static screen compresses to a few KB/s and the Chromecast
                    // never finishes buffering ("loading" forever). Pad to the target bitrate.
                    a.extend(s(&["-x264-params", "nal-hrd=cbr:filler=1"]));
                }
            }
        }
        let gop = ((req.fps.max(1) as f32) * o.gop_seconds.clamp(0.25, 5.0))
            .round()
            .max(1.0) as u32;
        a.extend(s(&[
            "-pix_fmt",
            "yuv420p",
            "-profile:v",
            "high",
            "-level",
            "4.1",
            "-bf",
            "0",
        ]));
        a.extend(s(&[
            "-g",
            &gop.to_string(),
            "-b:v",
            &format!("{br}k"),
            "-maxrate",
            &format!("{br}k"),
            "-bufsize",
            &format!("{}k", br * 2),
        ]));
    }
    if has_audio {
        if (o.mic_gain - 1.0).abs() > 0.01 && req.source_kind != "stream" {
            a.extend(s(&["-af", &format!("volume={}", o.mic_gain)]));
        }
        a.extend(s(&[
            "-c:a",
            "aac",
            "-b:a",
            &format!("{}k", o.audio_kbps),
            "-ar",
            "48000",
            "-ac",
            "2",
        ]));
    } else {
        a.push("-an".into());
    }
    a.extend(
        [
            "-f",
            "mp4",
            "-movflags",
            "frag_keyframe+empty_moov+default_base_moof",
            "-flush_packets",
            "1",
            "pipe:1",
        ]
        .map(String::from),
    );
    a
}

impl StreamServer {
    pub fn start(req: CastRequest, preview: PreviewFn) -> Result<Self> {
        let server = Arc::new(Server::http("0.0.0.0:0").map_err(|e| Error::Server(e.to_string()))?);
        let port = server
            .server_addr()
            .to_ip()
            .map(|a| a.port())
            .ok_or_else(|| Error::Server("no port assigned".into()))?;
        let stop = Arc::new(AtomicBool::new(false));
        let children: Arc<Mutex<Vec<Child>>> = Arc::new(Mutex::new(Vec::new()));

        let (srv, stp, kids) = (server.clone(), stop.clone(), children.clone());
        thread::spawn(move || {
            for request in srv.incoming_requests() {
                if stp.load(Ordering::Relaxed) {
                    break;
                }
                let req = req.clone();
                let kids = kids.clone();
                let preview = preview.clone();
                thread::spawn(move || serve(request, req, kids, preview));
            }
        });
        Ok(Self {
            port,
            stop,
            server,
            children,
        })
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.server.unblock();
        for c in lock(&self.children).iter_mut() {
            let _ = c.kill();
        }
    }
}

fn serve(
    request: tiny_http::Request,
    req: CastRequest,
    kids: Arc<Mutex<Vec<Child>>>,
    preview: PreviewFn,
) {
    // Probes (HEAD) get headers only: starting a capture for them would grab the camera
    // or screen a second time.
    if *request.method() == Method::Head {
        let _ = request.respond(
            Response::empty(StatusCode(200)).with_header(header("Content-Type", "video/mp4")),
        );
        return;
    }
    let mic = req.microphone.as_deref().filter(|m| !m.is_empty());
    let has_audio = req.source_kind == "stream" || mic.is_some();
    let mut cmd = ffmpeg_cmd();
    cmd.args(["-hide_banner", "-loglevel", "warning"]);
    cmd.args(input_args(&req));
    cmd.args(encoder_args(&req, has_audio));
    // Second output: small MJPEG feed for the in-app preview (the source is opened only once).
    let listener = if req.opts.preview {
        TcpListener::bind("127.0.0.1:0").ok()
    } else {
        None
    };
    if let Some(l) = &listener {
        let p = l.local_addr().map(|a| a.port()).unwrap_or(0);
        let flip = if req.opts.mirror { "hflip," } else { "" };
        cmd.args(["-an", "-vf"]);
        cmd.arg(format!("{flip}fps=15,scale=640:-2"));
        cmd.args(["-c:v", "mjpeg", "-q:v", "6", "-f", "image2pipe"]);
        cmd.arg(format!("tcp://127.0.0.1:{p}"));
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => {
            let _ = request.respond(Response::empty(StatusCode(500)));
            return;
        }
    };
    if let Some(l) = listener {
        thread::spawn(move || preview_relay(l, preview));
    }
    let Some(stdout) = child.stdout.take() else {
        return;
    };
    let pid = child.id();
    lock(&kids).push(child);

    // Returns when the client disconnects or ffmpeg exits.
    let _ = stream_live(request.into_writer(), stdout);

    let mut list = lock(&kids);
    if let Some(pos) = list.iter().position(|c| c.id() == pid) {
        let mut c = list.remove(pos);
        let _ = c.kill();
        let _ = c.wait();
    }
}

const LIVE_RESPONSE_HEAD: &[u8] = b"HTTP/1.1 200 OK\r\n\
Content-Type: video/mp4\r\n\
Access-Control-Allow-Origin: *\r\n\
Cache-Control: no-cache, no-store\r\n\
Transfer-Encoding: chunked\r\n\
Connection: close\r\n\r\n";

/// Encode one HTTP/1.1 chunk: hex length, CRLF, data, CRLF.
fn encode_chunk(data: &[u8]) -> Vec<u8> {
    let mut chunk = format!("{:x}\r\n", data.len()).into_bytes();
    chunk.extend_from_slice(data);
    chunk.extend_from_slice(b"\r\n");
    chunk
}

/// Send `source` to the client as a live chunked response, flushing after every read.
///
/// tiny_http's own body writer buffers (1 KB socket buffer plus an 8 KB chunk buffer) and
/// never flushes mid-stream, which holds back low-bitrate video for seconds. Writing the
/// response ourselves keeps latency to one read.
fn stream_live(mut out: impl Write, mut source: impl Read) -> io::Result<()> {
    out.write_all(LIVE_RESPONSE_HEAD)?;
    out.flush()?;
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = source.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&encode_chunk(&buf[..n]))?;
        out.flush()?;
    }
    out.write_all(b"0\r\n\r\n")?;
    out.flush()
}

fn header(name: &str, value: &str) -> Header {
    // Only called with fixed ASCII literals, which are always valid header text.
    Header::from_bytes(name, value).expect("static header is valid ASCII")
}

/// Lock a mutex, recovering the data if another thread panicked while holding it.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

const JPEG_SOI: [u8; 2] = [0xFF, 0xD8];
const JPEG_EOI: [u8; 2] = [0xFF, 0xD9];
/// Safety valve: drop the buffer if no complete frame ever shows up.
const MAX_PREVIEW_BUFFER: usize = 4 * 1024 * 1024;

fn find_marker(buf: &[u8], from: usize, marker: [u8; 2]) -> Option<usize> {
    buf[from..]
        .windows(2)
        .position(|w| w == marker)
        .map(|p| p + from)
}

/// Remove every complete JPEG frame from `buf` and return the newest one.
/// A trailing partial frame is kept for the next read; leading garbage is dropped.
fn take_latest_frame(buf: &mut Vec<u8>) -> Option<Vec<u8>> {
    let mut latest = None;
    while let Some(start) = find_marker(buf, 0, JPEG_SOI) {
        let Some(end) = find_marker(buf, start + 2, JPEG_EOI) else {
            buf.drain(..start);
            break;
        };
        let stop = end + 2;
        latest = Some(buf[start..stop].to_vec());
        buf.drain(..stop);
    }
    latest
}

/// Accept ffmpeg's preview connection and forward the newest JPEG frame of each read.
fn preview_relay(listener: TcpListener, preview: PreviewFn) {
    let Ok((mut sock, _)) = listener.accept() else {
        return;
    };
    let mut buf: Vec<u8> = Vec::with_capacity(128 * 1024);
    let mut chunk = [0u8; 16 * 1024];
    loop {
        match sock.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
        if let Some(frame) = take_latest_frame(&mut buf) {
            preview(frame);
        }
        if buf.len() > MAX_PREVIEW_BUFFER {
            buf.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(kind: &str) -> CastRequest {
        CastRequest::sample(kind, "src")
    }

    fn has_pair(args: &[String], key: &str, value: &str) -> bool {
        args.windows(2).any(|w| w[0] == key && w[1] == value)
    }

    #[test]
    fn software_encoder_defaults() {
        let a = encoder_args(&req("camera"), false);
        assert!(has_pair(&a, "-c:v", "libx264"));
        assert!(has_pair(&a, "-preset", "ultrafast"));
        assert!(has_pair(&a, "-g", "30")); // 30 fps x 1 s
        assert!(has_pair(&a, "-b:v", "4000k"));
        assert!(a.contains(&"-an".to_string()));
        assert_eq!(a.last().map(String::as_str), Some("pipe:1"));
    }

    #[test]
    fn screens_get_a_steady_bitrate_but_cameras_do_not() {
        for kind in ["window", "desktop"] {
            let a = encoder_args(&req(kind), false);
            assert!(
                has_pair(&a, "-x264-params", "nal-hrd=cbr:filler=1"),
                "{kind}"
            );
        }
        assert!(!encoder_args(&req("camera"), false).contains(&"-x264-params".to_string()));

        let mut off = req("window");
        off.opts.steady_bitrate = false;
        assert!(!encoder_args(&off, false).contains(&"-x264-params".to_string()));
    }

    /// A sink that records everything written and how often it was flushed.
    #[derive(Default)]
    struct FlushCounter {
        data: Vec<u8>,
        flushes: usize,
    }

    impl Write for FlushCounter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.data.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            self.flushes += 1;
            Ok(())
        }
    }

    /// A source that returns one prepared piece per read, like a slow pipe.
    struct Pieces(std::collections::VecDeque<Vec<u8>>);

    impl Read for Pieces {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.pop_front() {
                Some(piece) => {
                    buf[..piece.len()].copy_from_slice(&piece);
                    Ok(piece.len())
                }
                None => Ok(0),
            }
        }
    }

    #[test]
    fn chunks_are_framed_with_hex_length() {
        assert_eq!(encode_chunk(b"hello"), b"5\r\nhello\r\n");
        assert!(encode_chunk(&[0u8; 255]).starts_with(b"ff\r\n"));
    }

    #[test]
    fn live_stream_flushes_every_piece() {
        let source = Pieces([b"abc".to_vec(), b"defgh".to_vec()].into());
        let mut sink = FlushCounter::default();
        stream_live(&mut sink, source).unwrap();

        let text = String::from_utf8_lossy(&sink.data).to_string();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("Transfer-Encoding: chunked"));
        assert!(text.ends_with("3\r\nabc\r\n5\r\ndefgh\r\n0\r\n\r\n"));
        // headers + one flush per piece + the terminating chunk
        assert_eq!(sink.flushes, 4);
    }

    #[test]
    fn gpu_encoder_is_selected() {
        let mut r = req("camera");
        r.opts.encoder = "h264_nvenc".into();
        assert!(has_pair(&encoder_args(&r, false), "-c:v", "h264_nvenc"));
    }

    #[test]
    fn keyframe_interval_scales_with_fps() {
        let mut r = req("camera");
        r.fps = 25;
        r.opts.gop_seconds = 0.5;
        assert!(has_pair(&encoder_args(&r, false), "-g", "13"));
    }

    #[test]
    fn passthrough_only_applies_to_streams() {
        let mut r = req("stream");
        r.opts.passthrough = true;
        assert!(has_pair(&encoder_args(&r, true), "-c:v", "copy"));

        let mut c = req("camera");
        c.opts.passthrough = true;
        assert!(has_pair(&encoder_args(&c, false), "-c:v", "libx264"));
    }

    #[test]
    fn audio_uses_configured_bitrate_and_gain() {
        let mut r = req("camera");
        r.opts.audio_kbps = 192;
        r.opts.mic_gain = 2.0;
        let a = encoder_args(&r, true);
        assert!(has_pair(&a, "-b:a", "192k"));
        assert!(has_pair(&a, "-af", "volume=2"));
        assert!(!a.contains(&"-an".to_string()));
    }

    fn jpeg(payload: &[u8]) -> Vec<u8> {
        let mut f = JPEG_SOI.to_vec();
        f.extend_from_slice(payload);
        f.extend_from_slice(&JPEG_EOI);
        f
    }

    #[test]
    fn newest_frame_wins_and_buffer_is_drained() {
        let mut buf = [jpeg(b"one"), jpeg(b"two")].concat();
        assert_eq!(take_latest_frame(&mut buf), Some(jpeg(b"two")));
        assert!(buf.is_empty());
    }

    #[test]
    fn partial_frame_is_kept_and_garbage_dropped() {
        let mut buf = b"junk".to_vec();
        buf.extend_from_slice(&jpeg(b"done"));
        buf.extend_from_slice(&[0xFF, 0xD8, 1, 2, 3]); // unfinished frame
        assert_eq!(take_latest_frame(&mut buf), Some(jpeg(b"done")));
        assert_eq!(buf, vec![0xFF, 0xD8, 1, 2, 3]);
    }

    #[test]
    fn no_frame_returns_none() {
        let mut buf = vec![1, 2, 3];
        assert_eq!(take_latest_frame(&mut buf), None);
    }
}
