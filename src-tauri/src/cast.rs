//! Chromecast session: launches Default Media Receiver and loads our live stream URL.

use crate::stream::{PreviewFn, StreamServer};
use crate::CastRequest;
use rust_cast::channels::heartbeat::HeartbeatResponse;
use rust_cast::channels::media::{Media, StreamType};
use rust_cast::channels::receiver::CastDeviceApp;
use rust_cast::{CastDevice, ChannelMessage};
use std::net::UdpSocket;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::thread;
use std::time::Duration;

pub struct Session {
    server: StreamServer,
    stop_flag: Arc<AtomicBool>,
    ip: String,
    port: u16,
    /// App that was running on the Chromecast before we took over (relaunched on stop).
    prev_app: Option<String>,
    restore_prev: bool,
}

/// Read volume/mute from the Chromecast over a short-lived connection.
pub fn get_volume(ip: &str, port: u16) -> Result<crate::VolumeInfo, String> {
    let dev = CastDevice::connect_without_host_verification(ip.to_string(), port).map_err(|e| e.to_string())?;
    dev.connection.connect("receiver-0").map_err(|e| e.to_string())?;
    let st = dev.receiver.get_status().map_err(|e| e.to_string())?;
    Ok(crate::VolumeInfo {
        level: st.volume.level.unwrap_or(1.0),
        muted: st.volume.muted.unwrap_or(false),
    })
}

/// Set Chromecast volume (0.0 - 1.0) and mute state.
pub fn set_volume(ip: &str, port: u16, level: f32, muted: bool) -> Result<(), String> {
    let dev = CastDevice::connect_without_host_verification(ip.to_string(), port).map_err(|e| e.to_string())?;
    dev.connection.connect("receiver-0").map_err(|e| e.to_string())?;
    dev.receiver
        .set_volume((level.clamp(0.0, 1.0), muted))
        .map_err(|e| e.to_string())?;
    Ok(())
}

const DEFAULT_RECEIVER_ID: &str = "CC1AD845";
const BACKDROP_ID: &str = "E8C28D3C";

/// Local IPv4 address that routes to the Chromecast.
fn local_ip_for(target: &str) -> Result<String, String> {
    let s = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    s.connect((target, 8009)).map_err(|e| e.to_string())?;
    Ok(s.local_addr().map_err(|e| e.to_string())?.ip().to_string())
}

/// Connect, launch the receiver and load the stream. Runs on the session thread
/// because `CastDevice` is not `Send`.
fn connect_and_load<'a>(
    req: &CastRequest,
    url: String,
) -> Result<(CastDevice<'a>, Option<String>), String> {
    let device = CastDevice::connect_without_host_verification(req.device_ip.clone(), req.device_port)
        .map_err(|e| format!("Cannot connect to Chromecast: {e}"))?;
    device.connection.connect("receiver-0").map_err(|e| e.to_string())?;
    // Remember what was running so we can bring it back when casting stops.
    let prev_app = device.receiver.get_status().ok().and_then(|s| {
        s.applications
            .into_iter()
            .map(|a| a.app_id)
            .find(|id| id != DEFAULT_RECEIVER_ID && id != BACKDROP_ID)
    });
    let app = device
        .receiver
        .launch_app(&CastDeviceApp::DefaultMediaReceiver)
        .map_err(|e| format!("Cannot launch receiver: {e}"))?;
    device
        .connection
        .connect(app.transport_id.as_str())
        .map_err(|e| e.to_string())?;
    device
        .media
        .load(
            app.transport_id.as_str(),
            app.session_id.as_str(),
            &Media {
                content_id: url,
                stream_type: StreamType::Live,
                content_type: "video/mp4".into(),
                metadata: None,
                duration: None,
            },
        )
        .map_err(|e| format!("Load failed: {e}"))?;
    Ok((device, prev_app))
}

impl Session {
    pub fn start(
        req: CastRequest,
        preview: PreviewFn,
        status: impl Fn(&str) + Send + 'static,
    ) -> Result<Session, String> {
        status("connecting");
        let local_ip = local_ip_for(&req.device_ip)?;
        let server = StreamServer::start(req.clone(), preview)?;
        let url = format!("http://{}:{}/live.mp4", local_ip, server.port);

        let stop_flag = Arc::new(AtomicBool::new(false));
        let flag = stop_flag.clone();
        let (tx, rx) = mpsc::channel::<Result<Option<String>, String>>();
        let req2 = req.clone();

        thread::spawn(move || {
            let device = match connect_and_load(&req2, url) {
                Ok((d, prev)) => {
                    let _ = tx.send(Ok(prev));
                    d
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            };
            status("casting");
            // Keep the connection alive (answer pings) until stopped or disconnected.
            while !flag.load(Ordering::Relaxed) {
                match device.receive() {
                    Ok(ChannelMessage::Heartbeat(HeartbeatResponse::Ping)) => {
                        if device.heartbeat.pong().is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
            if !flag.load(Ordering::Relaxed) {
                status("disconnected");
            }
        });

        match rx.recv_timeout(Duration::from_secs(25)) {
            Ok(Ok(prev_app)) => Ok(Session {
                server,
                stop_flag,
                ip: req.device_ip,
                port: req.device_port,
                prev_app,
                restore_prev: req.opts.restore_prev,
            }),
            Ok(Err(e)) => {
                server.stop();
                Err(e)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::Relaxed);
                server.stop();
                Err("Timed out connecting to Chromecast".into())
            }
        }
    }

    pub fn stop(self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        self.server.stop();
        // Stop the receiver app over a fresh connection so we don't wait on the blocked reader.
        if let Ok(dev) = CastDevice::connect_without_host_verification(self.ip.clone(), self.port) {
            let _ = dev.connection.connect("receiver-0");
            if let Ok(status) = dev.receiver.get_status() {
                for app in status.applications {
                    let _ = dev.receiver.stop_app(app.session_id.as_str());
                }
            }
            // Bring back whatever was on the TV before we started (best effort).
            if let (true, Some(id)) = (self.restore_prev, &self.prev_app) {
                let _ = dev.receiver.launch_app(&CastDeviceApp::Custom(id.clone()));
            }
        }
    }
}
