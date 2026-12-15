//! Paramètres utilisateur, persistés en TOML.
//!
//! Rien ne s'active sans accord : toutes les options d'intégration système
//! valent `false` tant que l'utilisateur ne les a pas cochées.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeChoice {
    #[default]
    Sombre,
    Systeme,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 2] = [ThemeChoice::Sombre, ThemeChoice::Systeme];
}

impl std::fmt::Display for ThemeChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ThemeChoice::Sombre => "Sombre",
            ThemeChoice::Systeme => "Système",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StartScreen {
    #[default]
    Accueil,
    Bibliotheque,
    DerniereSession,
}

impl StartScreen {
    pub const ALL: [StartScreen; 3] =
        [StartScreen::Accueil, StartScreen::Bibliotheque, StartScreen::DerniereSession];
}

impl std::fmt::Display for StartScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            StartScreen::Accueil => "Accueil",
            StartScreen::Bibliotheque => "Bibliothèque",
            StartScreen::DerniereSession => "Dernière session",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Backdrop {
    /// Fond opaque `#12141A`.
    #[default]
    Opaque,
    /// Matériau Mica de Windows 11.
    Mica,
    /// Acrylic (verre dépoli plus marqué).
    Acrylic,
}

impl Backdrop {
    pub const ALL: [Backdrop; 3] = [Backdrop::Opaque, Backdrop::Mica, Backdrop::Acrylic];
    pub fn is_glass(self) -> bool {
        self != Backdrop::Opaque
    }
}

impl std::fmt::Display for Backdrop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Backdrop::Opaque => "Opaque",
            Backdrop::Mica => "Mica",
            Backdrop::Acrylic => "Acrylic",
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // Apparence
    pub theme: ThemeChoice,
    pub sidebar_at_startup: bool,
    pub reduce_motion: bool,
    /// « HyperGlass » : fond Mica/Acrylic via DWM.
    pub backdrop: Backdrop,

    // Lecture et fichiers
    pub resume_playback: bool,
    pub autoplay_next: bool,
    pub start_screen: StartScreen,
    pub hardware_decoding: bool,
    pub volume: f64,
    pub muted: bool,
    pub subtitle_scale: f64,
    pub slideshow_seconds: u64,
    pub preload_neighbors: usize,
    pub screenshot_dir: Option<PathBuf>,

    // Bibliothèque
    pub library_folders: Vec<PathBuf>,

    // Intégration système (aucune n'est active par défaut)
    pub first_run_done: bool,
    pub default_player: bool,
    pub start_with_windows: bool,
    pub smtc: bool,
    pub single_instance: bool,

    // Session
    pub last_session: Vec<PathBuf>,
    pub window_width: f32,
    pub window_height: f32,
    pub window_maximized: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::Sombre,
            sidebar_at_startup: true,
            reduce_motion: false,
            backdrop: Backdrop::Opaque,
            resume_playback: true,
            autoplay_next: false,
            start_screen: StartScreen::Accueil,
            hardware_decoding: true,
            volume: 100.0,
            muted: false,
            subtitle_scale: 1.0,
            slideshow_seconds: 4,
            preload_neighbors: 2,
            screenshot_dir: None,
            library_folders: Vec::new(),
            first_run_done: false,
            default_player: false,
            start_with_windows: false,
            smtc: true,
            single_instance: true,
            last_session: Vec::new(),
            window_width: 1280.0,
            window_height: 800.0,
            window_maximized: false,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        Self::load_from(&crate::paths::settings_file())
    }

    pub fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                log::warn!("paramètres illisibles ({e}), valeurs par défaut");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> crate::Result<()> {
        self.save_to(&crate::paths::settings_file())
    }

    /// Écriture atomique : fichier temporaire puis renommage.
    pub fn save_to(&self, path: &Path) -> crate::Result<()> {
        let text = toml::to_string_pretty(self).map_err(|e| crate::Error::Other(e.to_string()))?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn screenshot_dir(&self) -> PathBuf {
        self.screenshot_dir
            .clone()
            .unwrap_or_else(crate::paths::screenshots_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_system_level_is_enabled_by_default() {
        let s = Settings::default();
        assert!(!s.default_player);
        assert!(!s.start_with_windows);
        assert!(!s.first_run_done);
        assert_eq!(s.backdrop, Backdrop::Opaque);
    }

    #[test]
    fn roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let mut s = Settings::default();
        s.volume = 42.0;
        s.library_folders.push(PathBuf::from("C:/Photos"));
        s.save_to(&path).unwrap();
        let back = Settings::load_from(&path);
        assert_eq!(back.volume, 42.0);
        assert_eq!(back.library_folders, vec![PathBuf::from("C:/Photos")]);
    }

    #[test]
    fn unknown_or_missing_keys_fall_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.toml");
        std::fs::write(&path, "volume = 10.0\nunknown_key = 3\n").unwrap();
        let s = Settings::load_from(&path);
        assert_eq!(s.volume, 10.0);
        assert!(s.resume_playback);
    }
}
