//! Lecture vidéo via libmpv : décodage matériel (D3D11VA, NVDEC, VAAPI…),
//! sous-titres SRT/ASS stylés, pistes multiples, chapitres, boucle A-B.
//!
//! Le rendu passe par l'API render de mpv en mode logiciel (« sw ») : mpv
//! décode sur le GPU puis compose l'image (sous-titres compris) dans un
//! tampon aligné, que l'interface téléverse dans une texture wgpu. Cette voie
//! fonctionne quel que soit le backend wgpu (DX12, Vulkan, Metal).

pub mod mpv;
mod player;
mod thumbnailer;

pub use player::{Chapter, PlaybackState, Player, PlayerOptions, Track, TrackKind};
pub use thumbnailer::{SeekAt, ThumbRequest, ThumbResult, Thumbnailer};

use std::alloc::{self, Layout};
use std::sync::Arc;

/// Tampon d'octets aligné sur 64 (recommandé par le rendu logiciel de mpv).
pub struct AlignedBuf {
    ptr: *mut u8,
    len: usize,
}

unsafe impl Send for AlignedBuf {}
unsafe impl Sync for AlignedBuf {}

impl AlignedBuf {
    pub fn new(len: usize) -> Self {
        let len = len.max(64);
        let layout = Layout::from_size_align(len, 64).expect("taille de tampon");
        let ptr = unsafe { alloc::alloc_zeroed(layout) };
        if ptr.is_null() {
            alloc::handle_alloc_error(layout);
        }
        Self { ptr, len }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl std::ops::Deref for AlignedBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl std::ops::DerefMut for AlignedBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for AlignedBuf {
    fn drop(&mut self) {
        unsafe { alloc::dealloc(self.ptr, Layout::from_size_align_unchecked(self.len, 64)) }
    }
}

impl std::fmt::Debug for AlignedBuf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AlignedBuf({} o)", self.len)
    }
}

/// Une image vidéo rendue, au format RGB0 (le 4e octet est indéfini).
#[derive(Debug)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub data: AlignedBuf,
    /// Croît à chaque nouvelle image (évite les téléversements inutiles).
    pub generation: u64,
}

impl VideoFrame {
    /// Copie en RGBA compact (capture, miniature).
    pub fn to_rgba(&self) -> image::RgbaImage {
        let mut out = Vec::with_capacity(self.width as usize * self.height as usize * 4);
        for y in 0..self.height as usize {
            let row = &self.data[y * self.stride..y * self.stride + self.width as usize * 4];
            for px in row.chunks_exact(4) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        image::RgbaImage::from_raw(self.width, self.height, out).expect("dimensions cohérentes")
    }
}

pub type SharedFrame = Arc<VideoFrame>;

/// Taille de rendu : la vidéo est ajustée dans la cible sans dépasser sa
/// résolution d'origine, largeur arrondie à 16 px (stride aligné sur 64).
pub fn fit_render_size(video: (u32, u32), target: (u32, u32)) -> (u32, u32) {
    let (vw, vh) = (video.0.max(1) as f64, video.1.max(1) as f64);
    let (tw, th) = (target.0.max(16) as f64, target.1.max(16) as f64);
    let scale = (tw / vw).min(th / vh).min(1.0);
    let w = ((vw * scale) as u32 / 16 * 16).max(16);
    let h = ((vh * scale).round() as u32).max(2);
    (w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_size_fits_and_aligns() {
        assert_eq!(fit_render_size((1920, 1080), (4000, 4000)), (1920, 1080));
        let (w, h) = fit_render_size((1920, 1080), (960, 960));
        assert_eq!(w % 16, 0);
        assert!(w <= 960 && h <= 540 && h >= 530);
    }

    #[test]
    fn aligned_buffer_is_aligned() {
        let b = AlignedBuf::new(1000);
        assert_eq!(b.as_ptr() as usize % 64, 0);
        assert_eq!(b.len(), 1000);
    }
}
