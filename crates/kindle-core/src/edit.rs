//! Édition légère non destructive.
//!
//! L'original n'est jamais modifié : les réglages vivent en mémoire, sont
//! appliqués en direct par le shader de la visionneuse, puis « cuits » à
//! l'export par [`render`] avec exactement les mêmes formules.

use image::RgbaImage;
use std::path::Path;

/// Rotation par quarts de tour (sens horaire).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rotation {
    #[default]
    R0,
    R90,
    R180,
    R270,
}

impl Rotation {
    pub fn cw(self) -> Self {
        match self {
            Rotation::R0 => Rotation::R90,
            Rotation::R90 => Rotation::R180,
            Rotation::R180 => Rotation::R270,
            Rotation::R270 => Rotation::R0,
        }
    }

    pub fn ccw(self) -> Self {
        self.cw().cw().cw()
    }

    pub fn quarter_turns(self) -> u32 {
        match self {
            Rotation::R0 => 0,
            Rotation::R90 => 1,
            Rotation::R180 => 2,
            Rotation::R270 => 3,
        }
    }

    pub fn swaps_axes(self) -> bool {
        matches!(self, Rotation::R90 | Rotation::R270)
    }
}

/// Rectangle normalisé (0..1) dans l'espace de l'image affichée
/// (après rotation et miroir).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for CropRect {
    fn default() -> Self {
        Self::FULL
    }
}

impl CropRect {
    pub const FULL: CropRect = CropRect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };

    pub fn is_full(&self) -> bool {
        (self.x.abs() + self.y.abs() + (1.0 - self.w).abs() + (1.0 - self.h).abs()) < 1e-4
    }

    /// Ramène le rectangle dans l'image avec une taille minimale.
    pub fn clamped(self) -> Self {
        let w = self.w.clamp(0.02, 1.0);
        let h = self.h.clamp(0.02, 1.0);
        Self { x: self.x.clamp(0.0, 1.0 - w), y: self.y.clamp(0.0, 1.0 - h), w, h }
    }

    /// Rectangle centré de rapport `aspect` (largeur/hauteur, en pixels)
    /// le plus grand possible dans une image `img_w × img_h`.
    pub fn centered_aspect(aspect: f32, img_w: f32, img_h: f32) -> Self {
        let img_aspect = img_w / img_h;
        if aspect > img_aspect {
            let h = img_aspect / aspect;
            Self { x: 0.0, y: (1.0 - h) / 2.0, w: 1.0, h }
        } else {
            let w = aspect / img_aspect;
            Self { x: (1.0 - w) / 2.0, y: 0.0, w, h: 1.0 }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Adjustments {
    /// -1..1
    pub brightness: f32,
    /// -1..1
    pub contrast: f32,
    /// -1..1
    pub saturation: f32,
}

impl Adjustments {
    pub fn is_identity(&self) -> bool {
        self.brightness == 0.0 && self.contrast == 0.0 && self.saturation == 0.0
    }

    /// Même formule que `media_canvas.wgsl`.
    #[inline]
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let mut c = rgb.map(|v| v + self.brightness * 0.5);
        c = c.map(|v| (v - 0.5) * (1.0 + self.contrast) + 0.5);
        let luma = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
        c.map(|v| (luma + (v - luma) * (1.0 + self.saturation)).clamp(0.0, 1.0))
    }
}

/// L'ensemble des modifications d'une photo.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EditState {
    pub rotation: Rotation,
    pub flip_h: bool,
    pub flip_v: bool,
    pub crop: CropRect,
    pub adjust: Adjustments,
}

impl EditState {
    pub fn is_identity(&self) -> bool {
        self.rotation == Rotation::R0 && !self.flip_h && !self.flip_v && self.crop.is_full() && self.adjust.is_identity()
    }

    /// Dimensions affichées (après rotation et recadrage) d'une image `w × h`.
    pub fn output_size(&self, w: u32, h: u32) -> (u32, u32) {
        let (rw, rh) = if self.rotation.swaps_axes() { (h, w) } else { (w, h) };
        (
            ((rw as f32 * self.crop.w).round() as u32).max(1),
            ((rh as f32 * self.crop.h).round() as u32).max(1),
        )
    }
}

/// Applique les modifications à une image en pleine résolution.
pub fn render(src: &RgbaImage, edit: &EditState) -> RgbaImage {
    use image::imageops;
    let mut img = match edit.rotation {
        Rotation::R0 => src.clone(),
        Rotation::R90 => imageops::rotate90(src),
        Rotation::R180 => imageops::rotate180(src),
        Rotation::R270 => imageops::rotate270(src),
    };
    if edit.flip_h {
        imageops::flip_horizontal_in_place(&mut img);
    }
    if edit.flip_v {
        imageops::flip_vertical_in_place(&mut img);
    }
    if !edit.crop.is_full() {
        let c = edit.crop.clamped();
        let (w, h) = img.dimensions();
        let x = (c.x * w as f32).round() as u32;
        let y = (c.y * h as f32).round() as u32;
        let cw = ((c.w * w as f32).round() as u32).clamp(1, w - x.min(w - 1));
        let ch = ((c.h * h as f32).round() as u32).clamp(1, h - y.min(h - 1));
        img = imageops::crop_imm(&img, x, y, cw, ch).to_image();
    }
    if !edit.adjust.is_identity() {
        for px in img.pixels_mut() {
            let rgb = edit.adjust.apply([px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0]);
            px[0] = (rgb[0] * 255.0 + 0.5) as u8;
            px[1] = (rgb[1] * 255.0 + 0.5) as u8;
            px[2] = (rgb[2] * 255.0 + 0.5) as u8;
        }
    }
    img
}

/// Décode `src_path` en pleine résolution, applique `edit` et écrit `dst`.
/// Le format de sortie suit l'extension de `dst` (JPEG qualité 92 par défaut).
pub fn export(src_path: &Path, edit: &EditState, dst: &Path) -> crate::Result<()> {
    let src = crate::decode::decode_full(src_path)?;
    let out = render(&src, edit);
    let ext = crate::media::extension(dst).unwrap_or_else(|| "jpg".into());
    match ext.as_str() {
        "jpg" | "jpeg" => {
            let rgb = image::DynamicImage::ImageRgba8(out).into_rgb8();
            let file = std::io::BufWriter::new(std::fs::File::create(dst)?);
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 92);
            enc.encode_image(&rgb)?;
        }
        _ => out.save(dst)?,
    }
    Ok(())
}

/// Nom proposé pour l'export : `photo.jpg` → `photo (modifiée).jpg`.
pub fn suggested_export_path(src: &Path) -> std::path::PathBuf {
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
    let ext = match crate::media::extension(src).as_deref() {
        Some("png") => "png",
        Some("webp") => "webp",
        _ => "jpg",
    };
    let dir = src.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut candidate = dir.join(format!("{stem} (modifiée).{ext}"));
    let mut n = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{stem} (modifiée {n}).{ext}"));
        n += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_does_nothing() {
        let a = Adjustments::default();
        assert_eq!(a.apply([0.25, 0.5, 0.75]), [0.25, 0.5, 0.75]);
    }

    #[test]
    fn saturation_minus_one_is_grey() {
        let a = Adjustments { saturation: -1.0, ..Default::default() };
        let [r, g, b] = a.apply([1.0, 0.0, 0.0]);
        assert!((r - g).abs() < 1e-5 && (g - b).abs() < 1e-5);
    }

    #[test]
    fn render_rotates_and_crops() {
        let mut img = RgbaImage::new(4, 2);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        let edit = EditState { rotation: Rotation::R90, crop: CropRect { x: 0.5, y: 0.0, w: 0.5, h: 0.5 }, ..Default::default() };
        let out = render(&img, &edit);
        assert_eq!(out.dimensions(), (1, 2));
        // Après rotation horaire, le pixel (0,0) se retrouve en haut à droite.
        assert_eq!(out.get_pixel(0, 0)[0], 255);
        assert_eq!(edit.output_size(4, 2), (1, 2));
    }

    #[test]
    fn rotation_cycles() {
        assert_eq!(Rotation::R0.cw().cw().cw().cw(), Rotation::R0);
        assert_eq!(Rotation::R0.ccw(), Rotation::R270);
    }

    #[test]
    fn centered_aspect_fits() {
        let c = CropRect::centered_aspect(1.0, 200.0, 100.0);
        assert!((c.w - 0.5).abs() < 1e-6 && c.h == 1.0 && (c.x - 0.25).abs() < 1e-6);
    }
}
