//! # kindle-core
//!
//! Tout ce qui ne dépend pas de l'interface : formats de médias, décodage
//! d'images (raster, SVG, JPEG XL, RAW, WIC), EXIF, histogramme, cache de
//! miniatures SQLite, bibliothèque (récents, favoris, étiquettes, reprise),
//! navigation de dossier, paramètres, tokens de thème et lecture vidéo libmpv.
//!
//! Aucune fonction de ce crate ne doit être appelée sur le thread UI si elle
//! fait des I/O ou du décodage : l'application les exécute sur des threads
//! dédiés (`tokio::task::spawn_blocking`).

pub mod decode;
pub mod edit;
pub mod exif;
pub mod folder;
pub mod histogram;
pub mod library;
pub mod media;
pub mod natural;
pub mod paths;
pub mod settings;
pub mod theme;
pub mod thumbs;
pub mod timefmt;
pub mod video;

pub use media::MediaKind;

/// Erreur générique du cœur.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("E/S : {0}")]
    Io(#[from] std::io::Error),
    #[error("base de données : {0}")]
    Db(#[from] rusqlite::Error),
    #[error("image : {0}")]
    Image(#[from] image::ImageError),
    #[error("format non pris en charge : {0}")]
    Unsupported(String),
    #[error("décodage : {0}")]
    Decode(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
