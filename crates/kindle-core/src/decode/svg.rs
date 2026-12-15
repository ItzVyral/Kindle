//! SVG et SVGZ via resvg.

use super::DecodedImage;
use resvg::{tiny_skia, usvg};
use std::path::Path;
use std::sync::{Arc, OnceLock};

fn fontdb() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
    .clone()
}

/// Rend le SVG pour que son plus grand côté fasse au moins 1024 px
/// (une image vectorielle reste nette quand on zoome), au plus `max_dim`.
pub fn decode(path: &Path, max_dim: u32) -> crate::Result<DecodedImage> {
    let data = std::fs::read(path)?;
    let mut options = usvg::Options {
        resources_dir: path.parent().map(Path::to_path_buf),
        ..usvg::Options::default()
    };
    options.fontdb = fontdb();
    let tree = usvg::Tree::from_data(&data, &options).map_err(|e| crate::Error::Decode(e.to_string()))?;
    let size = tree.size();
    let (sw, sh) = (size.width().max(1.0), size.height().max(1.0));
    let longest = sw.max(sh);
    let target = longest.clamp(1024.0, max_dim as f32);
    let scale = target / longest;
    let w = (sw * scale).round().max(1.0) as u32;
    let h = (sh * scale).round().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or_else(|| crate::Error::Decode("SVG vide".into()))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let mut pixels = pixmap.take();
    unpremultiply(&mut pixels);
    let img = image::RgbaImage::from_raw(w, h, pixels).ok_or_else(|| crate::Error::Decode("SVG".into()))?;
    Ok(DecodedImage {
        width: w,
        height: h,
        pixels: Arc::new(img.into_raw()),
        source_width: sw.round() as u32,
        source_height: sh.round() as u32,
        frames: Vec::new(),
    })
}

/// tiny-skia produit de l'alpha prémultiplié ; le reste du pipeline attend de l'alpha droit.
pub fn unpremultiply(pixels: &mut [u8]) {
    for px in pixels.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}
