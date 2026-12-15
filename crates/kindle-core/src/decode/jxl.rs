//! JPEG XL via jxl-oxide (100 % Rust).

use image::RgbaImage;
use std::path::Path;

pub fn decode(path: &Path) -> crate::Result<RgbaImage> {
    let image = jxl_oxide::JxlImage::builder()
        .open(path)
        .map_err(|e| crate::Error::Decode(e.to_string()))?;
    let render = image.render_frame(0).map_err(|e| crate::Error::Decode(e.to_string()))?;
    let fb = render.image_all_channels();
    let (w, h, ch) = (fb.width(), fb.height(), fb.channels());
    let buf = fb.buf();
    let mut out = Vec::with_capacity(w * h * 4);
    let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    for px in buf.chunks_exact(ch.max(1)) {
        match ch {
            1 => out.extend_from_slice(&[to8(px[0]), to8(px[0]), to8(px[0]), 255]),
            2 => out.extend_from_slice(&[to8(px[0]), to8(px[0]), to8(px[0]), to8(px[1])]),
            3 => out.extend_from_slice(&[to8(px[0]), to8(px[1]), to8(px[2]), 255]),
            _ => out.extend_from_slice(&[to8(px[0]), to8(px[1]), to8(px[2]), to8(px[3])]),
        }
    }
    RgbaImage::from_raw(w as u32, h as u32, out).ok_or_else(|| crate::Error::Decode("JXL".into()))
}
