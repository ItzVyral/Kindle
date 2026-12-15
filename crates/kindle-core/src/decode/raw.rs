//! RAW d'appareil photo via rawloader, développé en demi-résolution :
//! chaque bloc 2×2 de la matrice de Bayer donne un pixel RVB. C'est rapide,
//! sans artefact de dématriçage, et largement suffisant pour l'aperçu.

use image::RgbaImage;
use std::path::Path;

/// XYZ (D65) → sRGB linéaire.
const XYZ_TO_SRGB: [[f32; 3]; 3] = [
    [3.2404542, -1.5371385, -0.4985314],
    [-0.9692660, 1.8760108, 0.0415560],
    [0.0556434, -0.2040259, 1.0572252],
];

pub fn decode(path: &Path) -> crate::Result<RgbaImage> {
    let raw = rawloader::decode_file(path).map_err(|e| crate::Error::Decode(e.to_string()))?;
    let rawloader::RawImageData::Integer(ref data) = raw.data else {
        return Err(crate::Error::Unsupported("RAW flottant".into()));
    };

    let [top, right, bottom, left] = raw.crops;
    let full_w = raw.width;
    let w = full_w.saturating_sub(left + right);
    let h = raw.height.saturating_sub(top + bottom);
    if w < 2 || h < 2 {
        return Err(crate::Error::Decode("RAW vide".into()));
    }

    let black = raw.blacklevels.map(|v| v as f32);
    let white = raw.whitelevels.map(|v| v as f32);
    let mut wb = raw.wb_coeffs;
    if !wb.iter().take(3).all(|v| v.is_finite() && *v > 0.0) {
        wb = raw.neutralwb();
    }
    let g = if wb[1] > 0.0 { wb[1] } else { 1.0 };
    let wb = [wb[0] / g, 1.0, wb[2] / g, if wb[3] > 0.0 { wb[3] / g } else { 1.0 }];

    let cam_to_xyz = raw.cam_to_xyz_normalized();
    let has_matrix = cam_to_xyz.iter().flatten().any(|v| *v != 0.0 && v.is_finite());
    let mut cam_to_srgb = [[0f32; 4]; 3];
    for i in 0..3 {
        for j in 0..4 {
            cam_to_srgb[i][j] = (0..3).map(|k| XYZ_TO_SRGB[i][k] * cam_to_xyz[k][j]).sum();
        }
    }

    let norm = |v: u16, c: usize| ((v as f32 - black[c]) / (white[c] - black[c]).max(1.0)).max(0.0);
    let gamma = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        let s = if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0 + 0.5) as u8
    };

    let (ow, oh) = (w / 2, h / 2);
    let mut out = vec![0u8; ow * oh * 4];

    if raw.cpp == 3 {
        // DNG linéaire déjà dématricé.
        for y in 0..oh {
            for x in 0..ow {
                let i = ((top + y * 2) * full_w + left + x * 2) * 3;
                let px = [norm(data[i], 0) * wb[0], norm(data[i + 1], 1), norm(data[i + 2], 2) * wb[2]];
                let o = (y * ow + x) * 4;
                out[o..o + 4].copy_from_slice(&[gamma(px[0]), gamma(px[1]), gamma(px[2]), 255]);
            }
        }
    } else {
        let cfa = raw.cropped_cfa();
        for y in 0..oh {
            for x in 0..ow {
                let mut sum = [0f32; 4];
                let mut cnt = [0f32; 4];
                for dy in 0..2 {
                    for dx in 0..2 {
                        let row = y * 2 + dy;
                        let col = x * 2 + dx;
                        let c = cfa.color_at(row, col).min(3);
                        let v = data[(top + row) * full_w + left + col];
                        sum[c] += norm(v, c) * wb[c];
                        cnt[c] += 1.0;
                    }
                }
                let mut cam = [0f32; 4];
                for c in 0..4 {
                    cam[c] = if cnt[c] > 0.0 { sum[c] / cnt[c] } else { 0.0 };
                }
                if cnt[3] == 0.0 {
                    cam[3] = 0.0;
                }
                let rgb = if has_matrix {
                    let mut o = [0f32; 3];
                    for i in 0..3 {
                        o[i] = (0..4).map(|j| cam_to_srgb[i][j] * cam[j]).sum();
                    }
                    o
                } else {
                    [cam[0], cam[1], cam[2]]
                };
                let o = (y * ow + x) * 4;
                out[o..o + 4].copy_from_slice(&[gamma(rgb[0]), gamma(rgb[1]), gamma(rgb[2]), 255]);
            }
        }
    }

    let img = RgbaImage::from_raw(ow as u32, oh as u32, out).ok_or_else(|| crate::Error::Decode("RAW".into()))?;
    Ok(super::apply_exif_orientation(img, raw.orientation.to_u16() as u32))
}
