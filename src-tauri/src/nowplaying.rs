//! "What is the TV playing?": app, title and (where the app exposes it) the media link.

use crate::cast::open_receiver;
use crate::{Error, Result};
use rust_cast::channels::media::{Metadata, StatusEntry};
use rust_cast::channels::receiver::Application;
use serde::Serialize;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

const BACKDROP_ID: &str = "E8C28D3C";
const YOUTUBE_ID: &str = "233637DE";
const MEDIA_NAMESPACE: &str = "urn:x-cast:com.google.cast.media";

/// How long to wait for the running app's name.
const BASIC_TIMEOUT: Duration = Duration::from_secs(8);
/// Extra time for media details. Some apps ignore media status requests entirely.
const DETAIL_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    /// True when the TV shows its home/ambient screen.
    pub idle: bool,
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub status_text: Option<String>,
    pub title: Option<String>,
    /// "playing", "paused", "buffering" or "idle".
    pub player_state: Option<String>,
    pub current_time: Option<f32>,
    pub duration: Option<f32>,
    /// Whatever identifies the media: a URL, or an app-specific id.
    pub content_id: Option<String>,
    pub content_type: Option<String>,
    /// A shareable link, when one can be worked out from the content id.
    pub url: Option<String>,
}

impl NowPlaying {
    fn from_app(app: &Application) -> Self {
        Self {
            app_id: Some(app.app_id.clone()),
            app_name: Some(app.display_name.clone()),
            status_text: Some(app.status_text.clone()).filter(|t| !t.is_empty()),
            ..Self::default()
        }
    }

    fn apply_entry(&mut self, entry: &StatusEntry) {
        self.player_state = Some(format!("{:?}", entry.player_state).to_lowercase());
        self.current_time = entry.current_time;
        if let Some(media) = &entry.media {
            self.content_id = Some(media.content_id.clone());
            self.content_type = Some(media.content_type.clone());
            self.duration = media.duration;
            self.title = media.metadata.as_ref().and_then(metadata_title);
            self.url = guess_url(
                self.app_id.as_deref().unwrap_or_default(),
                &media.content_id,
            );
        }
    }
}

fn metadata_title(metadata: &Metadata) -> Option<String> {
    match metadata {
        Metadata::Generic(m) => m.title.clone(),
        Metadata::Movie(m) => m.title.clone(),
        Metadata::TvShow(m) => m.series_title.clone().or_else(|| m.episode_title.clone()),
        Metadata::MusicTrack(m) => m.title.clone(),
        Metadata::Photo(m) => m.title.clone(),
    }
}

/// YouTube video ids are 11 characters from `A-Z a-z 0-9 _ -`.
fn is_youtube_id(s: &str) -> bool {
    s.len() == 11
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A link a person can open, if the content id reveals one.
fn guess_url(app_id: &str, content_id: &str) -> Option<String> {
    if content_id.starts_with("http://") || content_id.starts_with("https://") {
        return Some(content_id.to_string());
    }
    (app_id == YOUTUBE_ID && is_youtube_id(content_id))
        .then(|| format!("https://www.youtube.com/watch?v={content_id}"))
}

/// Ask the Chromecast what is running and, if the app allows it, what media it is playing.
pub fn now_playing(ip: &str, port: u16) -> Result<NowPlaying> {
    let (tx, rx) = mpsc::channel::<Result<NowPlaying>>();
    let ip = ip.to_string();
    // The worker may block forever on an app that never answers; it ends when the
    // Chromecast closes the connection, so don't wait for it.
    thread::spawn(move || query(&ip, port, &tx));

    // First message: what is running. Second (optional): media details.
    let mut info = rx
        .recv_timeout(BASIC_TIMEOUT)
        .map_err(|_| Error::Timeout)??;
    if let Ok(Ok(detailed)) = rx.recv_timeout(DETAIL_TIMEOUT) {
        info = detailed;
    }
    Ok(info)
}

fn query(ip: &str, port: u16, tx: &Sender<Result<NowPlaying>>) {
    let device = match open_receiver(ip, port) {
        Ok(d) => d,
        Err(e) => {
            let _ = tx.send(Err(e));
            return;
        }
    };
    let status = match device.receiver.get_status() {
        Ok(s) => s,
        Err(e) => {
            let _ = tx.send(Err(e.into()));
            return;
        }
    };
    let Some(app) = status
        .applications
        .into_iter()
        .find(|a| a.app_id != BACKDROP_ID)
    else {
        let _ = tx.send(Ok(NowPlaying {
            idle: true,
            ..NowPlaying::default()
        }));
        return;
    };

    let mut info = NowPlaying::from_app(&app);
    let _ = tx.send(Ok(info.clone()));

    if !app.namespaces.iter().any(|n| n == MEDIA_NAMESPACE) {
        return;
    }
    if device
        .connection
        .connect(app.transport_id.as_str())
        .is_err()
    {
        return;
    }
    let Ok(media) = device.media.get_status(app.transport_id.as_str(), None) else {
        return;
    };
    if let Some(entry) = media.entries.first() {
        info.apply_entry(entry);
        let _ = tx.send(Ok(info));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_cast::channels::media::{GenericMediaMetadata, TvShowMediaMetadata};

    #[test]
    fn http_content_ids_are_links() {
        assert_eq!(
            guess_url("CC1AD845", "http://192.168.1.5:5000/live.mp4").as_deref(),
            Some("http://192.168.1.5:5000/live.mp4")
        );
    }

    #[test]
    fn youtube_ids_become_watch_links() {
        assert_eq!(
            guess_url(YOUTUBE_ID, "dQw4w9WgXcQ").as_deref(),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
        );
    }

    #[test]
    fn other_apps_and_odd_ids_give_no_link() {
        assert_eq!(guess_url("CA5E8412", "81234567"), None); // another app, opaque id
        assert_eq!(guess_url(YOUTUBE_ID, "too-short"), None);
        assert_eq!(guess_url(YOUTUBE_ID, "has spaces!"), None);
    }

    #[test]
    fn title_comes_from_the_metadata_kind() {
        let generic = Metadata::Generic(GenericMediaMetadata {
            title: Some("A video".into()),
            ..GenericMediaMetadata::default()
        });
        assert_eq!(metadata_title(&generic).as_deref(), Some("A video"));

        let show = Metadata::TvShow(TvShowMediaMetadata {
            series_title: Some("The Show".into()),
            episode_title: Some("Pilot".into()),
            ..TvShowMediaMetadata::default()
        });
        assert_eq!(metadata_title(&show).as_deref(), Some("The Show"));
    }

    #[test]
    fn serialises_with_camel_case_keys() {
        let json = serde_json::to_string(&NowPlaying {
            idle: true,
            ..NowPlaying::default()
        })
        .unwrap();
        assert!(json.contains("\"playerState\":null"));
        assert!(json.contains("\"idle\":true"));
    }
}
