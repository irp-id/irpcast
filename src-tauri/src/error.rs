//! Application error type. It is sent to the UI as a readable message.

use serde::{Serialize, Serializer};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "ffmpeg could not be started ({0}). Install ffmpeg (https://ffmpeg.org) and make sure it is on your PATH."
    )]
    Ffmpeg(#[source] std::io::Error),

    #[error("Cannot connect to the Chromecast: {0}")]
    Connect(#[source] rust_cast::errors::Error),

    #[error("Chromecast error: {0}")]
    Cast(#[from] rust_cast::errors::Error),

    #[error("Device discovery failed: {0}")]
    Discovery(#[from] mdns_sd::Error),

    #[error("Network error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Cannot start the stream server: {0}")]
    Server(String),

    #[error("Timed out connecting to the Chromecast")]
    Timeout,

    #[error("{0}")]
    Unsupported(&'static str),

    #[error("Background task failed: {0}")]
    Task(String),
}

// Tauri sends command errors to the frontend as JSON, so serialise as the display text.
impl Serialize for Error {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialises_as_the_display_message() {
        let json = serde_json::to_string(&Error::Timeout).unwrap();
        assert_eq!(json, "\"Timed out connecting to the Chromecast\"");
    }

    #[test]
    fn unsupported_shows_its_text() {
        assert_eq!(Error::Unsupported("nope").to_string(), "nope");
    }
}
