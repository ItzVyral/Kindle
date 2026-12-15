//! Travaux asynchrones : tout ce qui touche au disque, au décodage ou aux
//! boîtes de dialogue système s'exécute ici, jamais sur le thread UI.

use kindle_core::decode::{self, DecodeOptions, DecodedImage};
use kindle_core::edit::EditState;
use kindle_core::exif::ExifInfo;
use kindle_core::histogram::Histogram;
use kindle_core::library::{Library, RecentEntry};
use kindle_core::thumbs::{Thumb, ThumbCache};
use kindle_core::MediaKind;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use tokio::sync::Semaphore;

/// Exécute `f` sur le pool bloquant de tokio.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.expect("tâche de fond interrompue")
}

/// Limite le nombre de décodages simultanés (mémoire, cœurs).
fn decode_slots() -> &'static Semaphore {
    static SLOTS: OnceLock<Semaphore> = OnceLock::new();
    SLOTS.get_or_init(|| {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        Semaphore::new(cores.clamp(2, 6))
    })
}

pub async fn image_thumbnail(cache: Option<Arc<ThumbCache>>, path: PathBuf, size: u32) -> Option<Thumb> {
    let _permit = decode_slots().acquire().await.ok()?;
    blocking(move || match cache {
        Some(c) => c.image_thumbnail(&path, size).ok(),
        None => decode::thumbnail(&path, size).ok().map(|i| Thumb::from_image(&i)),
    })
    .await
}

pub async fn cached_thumbnail(cache: Option<Arc<ThumbCache>>, path: PathBuf, size: u32) -> Option<Thumb> {
    let cache = cache?;
    blocking(move || cache.get(&path, size)).await
}

/// Photo décodée et ses informations annexes.
#[derive(Debug, Clone)]
pub struct PhotoData {
    pub path: PathBuf,
    pub image: Arc<DecodedImage>,
    pub exif: Option<ExifInfo>,
    pub histogram: Arc<Histogram>,
    pub file_size: u64,
}

pub async fn decode_photo(path: PathBuf) -> Result<Arc<PhotoData>, String> {
    let _permit = decode_slots().acquire().await.map_err(|e| e.to_string())?;
    blocking(move || {
        let t = std::time::Instant::now();
        let image = decode::decode(&path, DecodeOptions::default()).map_err(|e| e.to_string())?;
        log::debug!("{} décodée en {:?}", path.display(), t.elapsed());
        let exif = kindle_core::exif::read(&path);
        let histogram = Arc::new(Histogram::from_rgba(&image.pixels));
        let file_size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Ok(Arc::new(PhotoData { path, image: Arc::new(image), exif, histogram, file_size }))
    })
    .await
}

pub type Progress = Arc<std::collections::HashMap<PathBuf, f32>>;

/// Récents et avancement de lecture des vidéos (barre de reprise).
pub async fn load_recents(lib: Arc<Library>, limit: usize) -> (Arc<Vec<RecentEntry>>, Progress) {
    blocking(move || {
        let recents = lib.recents(limit);
        let progress = recents
            .iter()
            .filter(|r| r.item.kind == MediaKind::Video)
            .filter_map(|r| lib.progress(&r.item.path).map(|f| (r.item.path.clone(), f)))
            .collect();
        (Arc::new(recents), Arc::new(progress))
    })
    .await
}

pub async fn scan_folders(lib: Arc<Library>, folders: Vec<PathBuf>) -> Result<usize, String> {
    blocking(move || {
        let mut total = 0;
        for f in folders {
            lib.add_folder(&f).map_err(|e| e.to_string())?;
            total += lib.scan_folder(&f).map_err(|e| e.to_string())?;
        }
        Ok(total)
    })
    .await
}

pub async fn rescan_all(lib: Arc<Library>) -> Result<usize, String> {
    blocking(move || lib.rescan_all().map_err(|e| e.to_string())).await
}

// ---- Boîtes de dialogue natives -------------------------------------------------

pub async fn pick_files(kind: Option<MediaKind>) -> Vec<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new().set_title(match kind {
        Some(MediaKind::Video) => "Ouvrir une vidéo",
        Some(MediaKind::Image) => "Ouvrir une photo",
        None => "Ouvrir des médias",
    });
    let images: Vec<&str> = kindle_core::media::IMAGE_EXTENSIONS.to_vec();
    let videos: Vec<&str> = kindle_core::media::VIDEO_EXTENSIONS.to_vec();
    dialog = match kind {
        Some(MediaKind::Video) => dialog.add_filter("Vidéos", &videos),
        Some(MediaKind::Image) => dialog.add_filter("Images", &images),
        None => {
            let all: Vec<&str> = images.iter().chain(videos.iter()).copied().collect();
            dialog.add_filter("Médias", &all).add_filter("Images", &images).add_filter("Vidéos", &videos)
        }
    };
    if let Some(dir) = directories::UserDirs::new().and_then(|u| {
        match kind {
            Some(MediaKind::Video) => u.video_dir().map(|p| p.to_path_buf()),
            _ => u.picture_dir().map(|p| p.to_path_buf()),
        }
    }) {
        dialog = dialog.set_directory(dir);
    }
    dialog
        .pick_files()
        .await
        .map(|files| files.into_iter().map(|f| f.path().to_path_buf()).collect())
        .unwrap_or_default()
}

pub async fn pick_subtitle() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title("Ajouter des sous-titres")
        .add_filter("Sous-titres", kindle_core::media::SUBTITLE_EXTENSIONS)
        .pick_file()
        .await
        .map(|f| f.path().to_path_buf())
}

pub async fn pick_folder() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title("Ajouter un dossier à Kindle")
        .pick_folder()
        .await
        .map(|f| f.path().to_path_buf())
}

pub async fn pick_export_path(suggested: PathBuf) -> Option<PathBuf> {
    let name = suggested.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut d = rfd::AsyncFileDialog::new()
        .set_title("Exporter la photo modifiée")
        .set_file_name(name)
        .add_filter("JPEG", &["jpg", "jpeg"])
        .add_filter("PNG", &["png"])
        .add_filter("WebP", &["webp"])
        .add_filter("TIFF", &["tif", "tiff"]);
    if let Some(dir) = suggested.parent() {
        d = d.set_directory(dir);
    }
    d.save_file().await.map(|f| f.path().to_path_buf())
}

// ---- Actions sur fichiers ---------------------------------------------------------

pub async fn export_photo(src: PathBuf, edit: EditState, dst: PathBuf) -> Result<PathBuf, String> {
    blocking(move || kindle_core::edit::export(&src, &edit, &dst).map(|_| dst).map_err(|e| e.to_string())).await
}

pub async fn copy_image(image: Arc<DecodedImage>) -> Result<(), String> {
    blocking(move || {
        let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        clipboard
            .set_image(arboard::ImageData {
                width: image.width as usize,
                height: image.height as usize,
                bytes: std::borrow::Cow::Borrowed(&image.pixels),
            })
            .map_err(|e| e.to_string())
    })
    .await
}

pub async fn move_to_trash(path: PathBuf) -> Result<PathBuf, String> {
    blocking(move || trash::delete(&path).map(|_| path).map_err(|e| e.to_string())).await
}

pub async fn set_wallpaper(path: PathBuf) -> Result<(), String> {
    blocking(move || crate::platform::set_wallpaper(&path)).await
}
