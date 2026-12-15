//! Décodage d'images vers RGBA 8 bits, orientation EXIF appliquée.
//!
//! Chaîne de décodeurs :
//! 1. SVG/SVGZ → resvg ;
//! 2. JPEG XL → jxl-oxide ;
//! 3. RAW d'appareil → rawloader + dématriçage maison (demi-résolution) ;
//! 4. tout le reste → crate `image` (JPEG, PNG, GIF/APNG/WebP animés, TIFF…) ;
//! 5. en dernier recours sous Windows → WIC (HEIC/HEIF, AVIF, RAW via les
//!    extensions de codecs installées).

mod raster;
mod raw;
mod svg;
mod jxl;
#[cfg(windows)]
mod wic;

use crate::media;
use image::RgbaImage;
use std::path::Path;
use std::sync::Arc;

/// Plus grande dimension d'une texture (limite wgpu par défaut).
pub const MAX_TEXTURE_DIM: u32 = 8192;

/// Image prête à être envoyée au GPU.
#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    /// RGBA 8 bits, alpha non prémultiplié, `width * height * 4` octets.
    pub pixels: Arc<Vec<u8>>,
    /// Dimensions réelles du fichier (après orientation), avant réduction.
    pub source_width: u32,
    pub source_height: u32,
    /// Images d'une animation (GIF, APNG, WebP) ; vide pour une image fixe.
    pub frames: Vec<AnimFrame>,
}

#[derive(Debug, Clone)]
pub struct AnimFrame {
    pub pixels: Arc<Vec<u8>>,
    pub delay_ms: u32,
}

impl DecodedImage {
    pub fn from_rgba(img: RgbaImage, source: (u32, u32)) -> Self {
        let (width, height) = img.dimensions();
        Self {
            width,
            height,
            pixels: Arc::new(img.into_raw()),
            source_width: source.0,
            source_height: source.1,
            frames: Vec::new(),
        }
    }

    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }

    pub fn megapixels(&self) -> f64 {
        self.source_width as f64 * self.source_height as f64 / 1e6
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DecodeOptions {
    /// Réduit l'image pour que sa plus grande dimension tienne dans cette valeur.
    pub max_dim: u32,
    /// Décode toutes les images d'une animation.
    pub animations: bool,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        Self { max_dim: MAX_TEXTURE_DIM, animations: true }
    }
}

/// Décode `path` pour l'affichage.
pub fn decode(path: &Path, opts: DecodeOptions) -> crate::Result<DecodedImage> {
    let ext = media::extension(path).unwrap_or_default();
    let result = match ext.as_str() {
        "svg" | "svgz" => svg::decode(path, opts.max_dim.min(4096)),
        "jxl" => jxl::decode(path).map(|img| fit(img, opts.max_dim)),
        "heic" | "heif" | "hif" | "avif" => platform_decode(path).map(|img| fit(img, opts.max_dim)),
        _ if media::is_raw(path) => raw::decode(path)
            .or_else(|e| platform_decode(path).map_err(|_| e))
            .map(|img| fit(img, opts.max_dim)),
        _ => raster::decode(path, opts).or_else(|e| {
            log::debug!("image crate a échoué sur {} ({e}), essai WIC", path.display());
            platform_decode(path).map(|img| fit(img, opts.max_dim)).map_err(|_| e)
        }),
    };
    result
}

/// Décode en pleine résolution (export après édition).
pub fn decode_full(path: &Path) -> crate::Result<RgbaImage> {
    let img = decode(path, DecodeOptions { max_dim: u32::MAX, animations: false })?;
    RgbaImage::from_raw(img.width, img.height, Arc::try_unwrap(img.pixels).unwrap_or_else(|a| (*a).clone()))
        .ok_or_else(|| crate::Error::Decode("tampon incohérent".into()))
}

/// Miniature tenant dans `size × size`, orientation appliquée.
pub fn thumbnail(path: &Path, size: u32) -> crate::Result<RgbaImage> {
    let img = decode(path, DecodeOptions { max_dim: size.max(1) * 4, animations: false })?;
    let rgba = RgbaImage::from_raw(img.width, img.height, (*img.pixels).clone())
        .ok_or_else(|| crate::Error::Decode("tampon incohérent".into()))?;
    let dynimg = image::DynamicImage::ImageRgba8(rgba);
    Ok(dynimg.thumbnail(size, size).to_rgba8())
}

/// Réduit une image pour l'affichage si elle dépasse `max_dim`.
fn fit(img: RgbaImage, max_dim: u32) -> DecodedImage {
    let source = img.dimensions();
    DecodedImage::from_rgba(downscale(img, max_dim), source)
}

pub(crate) fn downscale(img: RgbaImage, max_dim: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w <= max_dim && h <= max_dim {
        return img;
    }
    let scale = max_dim as f64 / w.max(h) as f64;
    let nw = ((w as f64 * scale).round() as u32).max(1);
    let nh = ((h as f64 * scale).round() as u32).max(1);
    image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle)
}

/// Applique une orientation EXIF (1..=8) à une image.
pub fn apply_exif_orientation(img: RgbaImage, orientation: u32) -> RgbaImage {
    use image::imageops;
    match orientation {
        2 => imageops::flip_horizontal(&img),
        3 => imageops::rotate180(&img),
        4 => imageops::flip_vertical(&img),
        5 => imageops::flip_horizontal(&imageops::rotate90(&img)),
        6 => imageops::rotate90(&img),
        7 => imageops::flip_horizontal(&imageops::rotate270(&img)),
        8 => imageops::rotate270(&img),
        _ => img,
    }
}

fn platform_decode(path: &Path) -> crate::Result<RgbaImage> {
    #[cfg(windows)]
    {
        let img = wic::decode(path)?;
        Ok(apply_exif_orientation(img, crate::exif::orientation(path)))
    }
    #[cfg(not(windows))]
    {
        Err(crate::Error::Unsupported(format!(
            "{} (aucun décodeur système)",
            path.display()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientation_6_rotates_clockwise() {
        let mut img = RgbaImage::new(2, 1);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        let out = apply_exif_orientation(img, 6);
        assert_eq!(out.dimensions(), (1, 2));
        assert_eq!(out.get_pixel(0, 0)[0], 255);
    }

    #[test]
    fn downscale_respects_max_dim() {
        let img = RgbaImage::new(1000, 500);
        let out = downscale(img, 100);
        assert_eq!(out.dimensions(), (100, 50));
    }

    #[test]
    fn decodes_png_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.png");
        let mut img = RgbaImage::new(3, 2);
        img.put_pixel(2, 1, image::Rgba([1, 2, 3, 255]));
        img.save(&path).unwrap();
        let d = decode(&path, DecodeOptions::default()).unwrap();
        assert_eq!((d.width, d.height), (3, 2));
        assert_eq!(&d.pixels[(1 * 3 + 2) * 4..(1 * 3 + 2) * 4 + 4], &[1, 2, 3, 255]);
    }
}
