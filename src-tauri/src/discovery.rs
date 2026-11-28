//! Chromecast discovery over mDNS (_googlecast._tcp).

use mdns_sd::{ServiceDaemon, ServiceEvent};
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Serialize, Clone)]
pub struct CastTarget {
    pub id: String,
    pub name: String,
    pub model: String,
    pub ip: String,
    pub port: u16,
}

pub fn discover(timeout_ms: u64) -> Result<Vec<CastTarget>, String> {
    let daemon = ServiceDaemon::new().map_err(|e| e.to_string())?;
    let rx = daemon
        .browse("_googlecast._tcp.local.")
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut found: Vec<CastTarget> = Vec::new();

    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(ServiceEvent::ServiceResolved(info)) => {
                let ip = info
                    .get_addresses_v4()
                    .into_iter()
                    .next()
                    .map(|a| a.to_string());
                let Some(ip) = ip else { continue };
                let prop = |k: &str| info.get_property_val_str(k).unwrap_or("").to_string();
                let id = prop("id");
                let name = {
                    let n = prop("fn");
                    if n.is_empty() {
                        info.get_fullname().to_string()
                    } else {
                        n
                    }
                };
                if found.iter().any(|f| f.id == id && !id.is_empty()) {
                    continue;
                }
                found.push(CastTarget {
                    id,
                    name,
                    model: prop("md"),
                    ip,
                    port: info.get_port(),
                });
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = daemon.shutdown();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}
