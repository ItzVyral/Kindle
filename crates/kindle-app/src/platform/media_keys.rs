//! Contrôles multimédia du système : SMTC sous Windows (touches multimédia,
//! panneau du volume, écran de verrouillage), MPRIS sous Linux,
//! MediaRemote sous macOS — via `souvlaki`.

use crate::app::Message;
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MediaKey {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    SeekBy(f64),
    SetPosition(f64),
    Raise,
}

pub struct SystemMedia {
    controls: MediaControls,
    last: Option<(String, bool, u64)>,
}

impl SystemMedia {
    pub fn new(hwnd: Option<u64>) -> Option<Self> {
        #[cfg(windows)]
        let hwnd = Some(hwnd? as usize as *mut std::ffi::c_void);
        #[cfg(not(windows))]
        let hwnd = {
            let _ = hwnd;
            None
        };
        let config = PlatformConfig { dbus_name: "kindle", display_name: "Kindle", hwnd };
        let mut controls = match MediaControls::new(config) {
            Ok(c) => c,
            Err(e) => {
                log::warn!("contrôles multimédia indisponibles : {e:?}");
                return None;
            }
        };
        let attached = controls.attach(|event: MediaControlEvent| {
            let key = match event {
                MediaControlEvent::Play => MediaKey::Play,
                MediaControlEvent::Pause => MediaKey::Pause,
                MediaControlEvent::Toggle => MediaKey::Toggle,
                MediaControlEvent::Next => MediaKey::Next,
                MediaControlEvent::Previous => MediaKey::Previous,
                MediaControlEvent::Stop => MediaKey::Stop,
                MediaControlEvent::Seek(dir) => MediaKey::SeekBy(match dir {
                    souvlaki::SeekDirection::Forward => 10.0,
                    souvlaki::SeekDirection::Backward => -10.0,
                }),
                MediaControlEvent::SeekBy(dir, d) => MediaKey::SeekBy(match dir {
                    souvlaki::SeekDirection::Forward => d.as_secs_f64(),
                    souvlaki::SeekDirection::Backward => -d.as_secs_f64(),
                }),
                MediaControlEvent::SetPosition(MediaPosition(d)) => MediaKey::SetPosition(d.as_secs_f64()),
                MediaControlEvent::Raise => MediaKey::Raise,
                _ => return,
            };
            crate::bus::send(Message::MediaKey(key));
        });
        if let Err(e) = attached {
            log::warn!("SMTC : {e:?}");
            return None;
        }
        Some(Self { controls, last: None })
    }

    /// Publie le titre et l'état de lecture (sans spammer le système).
    pub fn update(&mut self, title: &str, playing: bool, position: f64, duration: f64) {
        let key = (title.to_string(), playing, position as u64);
        if self.last.as_ref() == Some(&key) {
            return;
        }
        let title_changed = self.last.as_ref().map(|l| l.0 != key.0).unwrap_or(true);
        self.last = Some(key);
        if title_changed {
            let _ = self.controls.set_metadata(MediaMetadata {
                title: Some(title),
                artist: Some("Kindle"),
                duration: (duration > 0.0).then(|| Duration::from_secs_f64(duration)),
                ..Default::default()
            });
        }
        let progress = Some(MediaPosition(Duration::from_secs_f64(position.max(0.0))));
        let _ = self.controls.set_playback(if playing {
            MediaPlayback::Playing { progress }
        } else {
            MediaPlayback::Paused { progress }
        });
    }

    pub fn stop(&mut self) {
        self.last = None;
        let _ = self.controls.set_playback(MediaPlayback::Stopped);
    }
}
