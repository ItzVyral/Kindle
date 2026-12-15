//! Classification des fichiers par extension.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum MediaKind {
    Image,
    Video,
}

/// Extensions d'images reconnues (décodées par `image`, resvg, jxl-oxide,
/// rawloader ou WIC selon le format).
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "apng", "gif", "webp", "bmp", "dib", "tif", "tiff", "ico",
    "tga", "pnm", "pbm", "pgm", "ppm", "hdr", "qoi", "dds", "avif", "heic", "heif", "hif", "jxl",
    "svg", "svgz", // RAW d'appareils photo
    "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "orf", "rw2", "raf", "dng", "pef",
    "srw", "erf", "kdc", "dcr", "mos", "mrw", "3fr", "iiq", "x3f",
];

/// Extensions vidéo et audio confiées à libmpv.
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "mov", "avi", "wmv", "flv", "f4v", "mpg", "mpeg", "m2v", "ts",
    "m2ts", "mts", "vob", "ogv", "3gp", "3g2", "hevc", "h265", "h264", "264", "265", "av1", "ivf",
    "rm", "rmvb", "asf", "divx", "y4m",
];

/// Extensions de sous-titres externes chargés à côté d'une vidéo.
pub const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "sup"];

pub const RAW_EXTENSIONS: &[&str] = &[
    "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "orf", "rw2", "raf", "dng", "pef",
    "srw", "erf", "kdc", "dcr", "mos", "mrw", "3fr", "iiq", "x3f",
];

pub fn extension(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
}

pub fn kind_of(path: &Path) -> Option<MediaKind> {
    let ext = extension(path)?;
    if IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        Some(MediaKind::Image)
    } else if VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        Some(MediaKind::Video)
    } else {
        None
    }
}

pub fn is_media(path: &Path) -> bool {
    kind_of(path).is_some()
}

pub fn is_raw(path: &Path) -> bool {
    extension(path).is_some_and(|e| RAW_EXTENSIONS.contains(&e.as_str()))
}

/// Libellé court du format, tel qu'affiché sur les vignettes (« JPG », « MP4 »).
pub fn format_label(path: &Path) -> String {
    match extension(path).as_deref() {
        Some("jpeg" | "jpe" | "jfif") => "JPG".into(),
        Some("tiff") => "TIF".into(),
        Some(ext) => ext.to_ascii_uppercase(),
        None => "?".into(),
    }
}

/// Nom lisible du format pour le panneau d'informations (« JPEG », « PNG »).
pub fn format_name(path: &Path) -> String {
    match extension(path).as_deref() {
        Some("jpg" | "jpeg" | "jpe" | "jfif") => "JPEG".into(),
        Some("tif" | "tiff") => "TIFF".into(),
        Some("heic" | "heif" | "hif") => "HEIF".into(),
        Some("jxl") => "JPEG XL".into(),
        Some(e) if RAW_EXTENSIONS.contains(&e) => format!("RAW ({})", e.to_ascii_uppercase()),
        Some(e) => e.to_ascii_uppercase(),
        None => "Inconnu".into(),
    }
}

/// Taille lisible en unités françaises (« 5,8 Mo »).
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["o", "Ko", "Mo", "Go", "To"];
    if bytes < 1024 {
        return format!("{bytes} o");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit]).replace('.', ",")
}

/// Entier avec espace fine comme séparateur de milliers (« 4 032 »).
pub fn group_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{202F}');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn classifies_by_extension() {
        assert_eq!(kind_of(&PathBuf::from("a/b/Photo.JPG")), Some(MediaKind::Image));
        assert_eq!(kind_of(&PathBuf::from("film.mkv")), Some(MediaKind::Video));
        assert_eq!(kind_of(&PathBuf::from("notes.txt")), None);
        assert!(is_raw(&PathBuf::from("x.CR3")));
    }

    #[test]
    fn formats_sizes_and_numbers() {
        assert_eq!(human_size(512), "512 o");
        assert_eq!(human_size(6_081_740), "5,8 Mo");
        assert_eq!(group_thousands(4032), "4\u{202F}032");
        assert_eq!(group_thousands(999), "999");
    }
}
