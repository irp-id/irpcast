//! Local HTTP server: every GET spawns ffmpeg and pipes live fragmented MP4 to the client.

use crate::camera::{ffmpeg_cmd, input_args};
use crate::CastRequest;
use std::io::Read;
use std::net::TcpListener;
use std::process::{Child, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;
use tiny_http::{Header, Response, Server, StatusCode};

pub type PreviewFn = Arc<dyn Fn(Vec<u8>) + Send + Sync>;

pub struct StreamServer {
    pub port: u16,
    stop: Arc<AtomicBool>,
    server: Arc<Server>,
    children: Arc<Mutex<Vec<Child>>>,
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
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
            "h264_nvenc" => a.extend(s(&["-c:v", "h264_nvenc", "-preset", "p1", "-tune", "ll", "-rc", "cbr", "-zerolatency", "1"])),
            "h264_qsv" => a.extend(s(&["-c:v", "h264_qsv", "-preset", "veryfast", "-look_ahead", "0"])),
            "h264_amf" => a.extend(s(&["-c:v", "h264_amf", "-usage", "ultralowlatency", "-rc", "cbr"])),
            _ => a.extend(s(&["-c:v", "libx264", "-preset", &o.preset, "-tune", "zerolatency"])),
        }
        let gop = ((req.fps.max(1) as f32) * o.gop_seconds.clamp(0.25, 5.0)).round().max(1.0) as u32;
        a.extend(s(&["-pix_fmt", "yuv420p", "-profile:v", "high", "-level", "4.1", "-bf", "0"]));
        a.extend(s(&[
            "-g", &gop.to_string(),
            "-b:v", &format!("{br}k"),
            "-maxrate", &format!("{br}k"),
            "-bufsize", &format!("{}k", br * 2),
        ]));
    }
    if has_audio {
        if (o.mic_gain - 1.0).abs() > 0.01 && req.source_kind != "stream" {
            a.extend(s(&["-af", &format!("volume={}", o.mic_gain)]));
        }
        a.extend(s(&["-c:a", "aac", "-b:a", &format!("{}k", o.audio_kbps), "-ar", "48000", "-ac", "2"]));
    } else {
        a.push("-an".into());
    }
    a.extend(
        [
            "-f", "mp4", "-movflags", "frag_keyframe+empty_moov+default_base_moof",
            "-flush_packets", "1", "pipe:1",
        ]
        .map(String::from),
    );
    a
}

impl StreamServer {
    pub fn start(req: CastRequest, preview: PreviewFn) -> Result<Self, String> {
        let server = Arc::new(Server::http("0.0.0.0:0").map_err(|e| e.to_string())?);
        let port = server.server_addr().to_ip().map(|a| a.port()).ok_or("no port")?;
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
        Ok(Self { port, stop, server, children })
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.server.unblock();
        for c in self.children.lock().unwrap().iter_mut() {
            let _ = c.kill();
        }
    }
}

fn serve(request: tiny_http::Request, req: CastRequest, kids: Arc<Mutex<Vec<Child>>>, preview: PreviewFn) {
    let mic = req.microphone.as_deref().filter(|m| !m.is_empty());
    let has_audio = req.source_kind == "stream" || mic.is_some();
    let mut cmd = ffmpeg_cmd();
    cmd.args(["-hide_banner", "-loglevel", "warning"]);
    cmd.args(input_args(&req));
    cmd.args(encoder_args(&req, has_audio));
    // Second output: small MJPEG feed for the in-app preview (the source is opened only once).
    let listener = if req.opts.preview { TcpListener::bind("127.0.0.1:0").ok() } else { None };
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
    let Some(stdout) = child.stdout.take() else { return };
    let pid = child.id();
    kids.lock().unwrap().push(child);

    let headers = vec![
        Header::from_bytes("Content-Type", "video/mp4").unwrap(),
        Header::from_bytes("Access-Control-Allow-Origin", "*").unwrap(),
        Header::from_bytes("Cache-Control", "no-cache, no-store").unwrap(),
    ];
    // Unknown length -> chunked transfer encoding (live stream).
    let resp = Response::new(StatusCode(200), headers, ReadWrap(stdout), None, None);
    let _ = request.respond(resp); // returns when client disconnects or ffmpeg exits

    let mut list = kids.lock().unwrap();
    if let Some(pos) = list.iter().position(|c| c.id() == pid) {
        let mut c = list.remove(pos);
        let _ = c.kill();
        let _ = c.wait();
    }
}

struct ReadWrap(std::process::ChildStdout);
impl Read for ReadWrap {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

/// Accept ffmpeg's preview connection and forward complete JPEG frames.
fn preview_relay(listener: TcpListener, preview: PreviewFn) {
    let Ok((mut sock, _)) = listener.accept() else { return };
    let mut buf: Vec<u8> = Vec::with_capacity(128 * 1024);
    let mut chunk = [0u8; 16 * 1024];
    loop {
        match sock.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
        // Emit complete frames (SOI FFD8 ... EOI FFD9); keep only the newest per read.
        let mut latest: Option<Vec<u8>> = None;
        while let Some(start) = buf.windows(2).position(|w| w == [0xFF, 0xD8]) {
            let Some(end) = buf[start + 2..].windows(2).position(|w| w == [0xFF, 0xD9]) else {
                buf.drain(..start);
                break;
            };
            let stop = start + 2 + end + 2;
            latest = Some(buf[start..stop].to_vec());
            buf.drain(..stop);
        }
        if let Some(f) = latest {
            preview(f);
        }
        if buf.len() > 4 * 1024 * 1024 {
            buf.clear();
        }
    }
}
