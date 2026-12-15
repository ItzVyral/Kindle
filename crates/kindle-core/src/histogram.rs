//! Histogrammes RVB et luminance (256 classes) pour le panneau d'informations.

#[derive(Debug, Clone)]
pub struct Histogram {
    pub red: [u32; 256],
    pub green: [u32; 256],
    pub blue: [u32; 256],
    pub luma: [u32; 256],
    pub max: u32,
}

impl Histogram {
    /// Calcule l'histogramme d'un tampon RGBA. Échantillonne au plus
    /// ~1 million de pixels pour rester instantané sur les grandes photos.
    pub fn from_rgba(pixels: &[u8]) -> Self {
        let mut h = Histogram { red: [0; 256], green: [0; 256], blue: [0; 256], luma: [0; 256], max: 0 };
        let count = pixels.len() / 4;
        let step = (count / 1_000_000).max(1);
        for px in pixels.chunks_exact(4).step_by(step) {
            if px[3] == 0 {
                continue;
            }
            let (r, g, b) = (px[0], px[1], px[2]);
            h.red[r as usize] += 1;
            h.green[g as usize] += 1;
            h.blue[b as usize] += 1;
            let y = (r as u32 * 2126 + g as u32 * 7152 + b as u32 * 722) / 10_000;
            h.luma[y.min(255) as usize] += 1;
        }
        // Le maximum ignore les extrêmes (souvent écrêtés) pour une courbe lisible.
        h.max = (1..255)
            .map(|i| h.red[i].max(h.green[i]).max(h.blue[i]).max(h.luma[i]))
            .max()
            .unwrap_or(1)
            .max(1);
        h
    }

    /// Valeurs normalisées 0..1 pour le tracé.
    pub fn normalized(&self, channel: &[u32; 256]) -> [f32; 256] {
        let mut out = [0f32; 256];
        for (o, v) in out.iter_mut().zip(channel) {
            *o = (*v as f32 / self.max as f32).min(1.0);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts_pixels() {
        let px = [255u8, 0, 0, 255, 0, 0, 0, 255];
        let h = super::Histogram::from_rgba(&px);
        assert_eq!(h.red[255], 1);
        assert_eq!(h.red[0], 1);
        assert_eq!(h.green[0], 2);
    }
}
