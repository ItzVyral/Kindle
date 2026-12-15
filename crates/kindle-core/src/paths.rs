//! Emplacements des fichiers de Kindle (configuration, données, cache).

use std::path::PathBuf;
use std::sync::OnceLock;

fn dirs() -> Option<&'static directories::ProjectDirs> {
    static DIRS: OnceLock<Option<directories::ProjectDirs>> = OnceLock::new();
    DIRS.get_or_init(|| directories::ProjectDirs::from("app", "ItzVyral", "Kindle"))
        .as_ref()
}

fn ensure(path: PathBuf) -> PathBuf {
    let _ = std::fs::create_dir_all(&path);
    path
}

/// Dossier de configuration (`settings.toml`, `theme.toml`).
pub fn config_dir() -> PathBuf {
    ensure(
        dirs()
            .map(|d| d.config_dir().to_path_buf())
            .unwrap_or_else(|| std::env::temp_dir().join("kindle").join("config")),
    )
}

/// Dossier de données (`library.db`).
pub fn data_dir() -> PathBuf {
    ensure(
        dirs()
            .map(|d| d.data_dir().to_path_buf())
            .unwrap_or_else(|| std::env::temp_dir().join("kindle").join("data")),
    )
}

/// Dossier de cache (`thumbs.db`).
pub fn cache_dir() -> PathBuf {
    ensure(
        dirs()
            .map(|d| d.cache_dir().to_path_buf())
            .unwrap_or_else(|| std::env::temp_dir().join("kindle").join("cache")),
    )
}

pub fn settings_file() -> PathBuf {
    config_dir().join("settings.toml")
}

pub fn theme_file() -> PathBuf {
    config_dir().join("theme.toml")
}

pub fn library_db() -> PathBuf {
    data_dir().join("library.db")
}

pub fn thumbs_db() -> PathBuf {
    cache_dir().join("thumbs.db")
}

/// Fichier de thème partagé avec rustyfiles, s'il existe.
///
/// Les deux applications lisent le même format de tokens ; rustyfiles range
/// le sien sous `%APPDATA%\ItzVyral\rustyfiles\config\theme.toml`.
pub fn shared_theme_file() -> Option<PathBuf> {
    let dirs = directories::ProjectDirs::from("app", "ItzVyral", "rustyfiles")?;
    let path = dirs.config_dir().join("theme.toml");
    path.exists().then_some(path)
}

/// Dossier par défaut des captures d'écran vidéo.
pub fn screenshots_dir() -> PathBuf {
    let base = directories::UserDirs::new()
        .and_then(|u| u.picture_dir().map(|p| p.to_path_buf()))
        .unwrap_or_else(std::env::temp_dir);
    ensure(base.join("Kindle"))
}
