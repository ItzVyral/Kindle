//! Formats pris en charge par le crate `image`, y compris les animations.

use super::{AnimFrame, DecodeOptions, DecodedImage};
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageReader};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

/// Au-delà, les animations sont tronquées pour ne pas saturer la mémoire.
const MAX_ANIMATION_BYTES: usize = 768 * 1024 * 1024;

pub fn decode(path: &Path, opts: DecodeOptions) -> crate::Result<DecodedImage> {
    if opts.animations {
        if let Some(anim) = try_animation(path, opts)? {
            return Ok(anim);
        }
    }

    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    reader.no_limits();
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    let source = (img.width(), img.height());
    let rgba = img.into_rgba8();
    Ok(DecodedImage::from_rgba(super::downscale(rgba, opts.max_dim), source))
}

fn try_animation(path: &Path, opts: DecodeOptions) -> crate::Result<Option<DecodedImage>> {
    let ext = crate::media::extension(path).unwrap_or_default();
    let open = || -> crate::Result<BufReader<File>> { Ok(BufReader::new(File::open(path)?)) };
    let frames = match ext.as_str() {
        "gif" => {
            let decoder = image::codecs::gif::GifDecoder::new(open()?)?;
            decoder.into_frames()
        }
        "webp" => {
            let decoder = image::codecs::webp::WebPDecoder::new(open()?)?;
            if !decoder.has_animation() {
                return Ok(None);
            }
            decoder.into_frames()
        }
        "png" | "apng" => {
            let decoder = image::codecs::png::PngDecoder::new(open()?)?;
            if !decoder.is_apng()? {
                return Ok(None);
            }
            decoder.apng()?.into_frames()
        }
        _ => return Ok(None),
    };

    let mut out: Vec<AnimFrame> = Vec::new();
    let mut size = (0, 0);
    let mut total = 0usize;
    for frame in frames {
        let frame = frame?;
        let (num, den) = frame.delay().numer_denom_ms();
        let delay_ms = if den == 0 { 100 } else { (num / den).max(20) };
        let buffer = super::downscale(frame.into_buffer(), opts.max_dim);
        size = buffer.dimensions();
        total += buffer.len();
        out.push(AnimFrame { pixels: Arc::new(buffer.into_raw()), delay_ms });
        if total > MAX_ANIMATION_BYTES {
            log::warn!("animation {} tronquée à {} images", path.display(), out.len());
            break;
        }
    }
    if out.len() <= 1 {
        // Une seule image : on laisse le chemin normal gérer l'orientation.
        return Ok(None);
    }
    let first = out[0].pixels.clone();
    Ok(Some(DecodedImage {
        width: size.0,
        height: size.1,
        pixels: first,
        source_width: size.0,
        source_height: size.1,
        frames: out,
    }))
}
