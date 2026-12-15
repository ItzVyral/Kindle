//! Lecture des métadonnées EXIF pour le panneau d'informations.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct ExifInfo {
    /// Orientation EXIF 1..=8 (1 = normale).
    pub orientation: u32,
    /// Date de prise de vue, déjà mise en forme (« 12 octobre 2025 · 07:18 »).
    pub date_taken: Option<String>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub exposure: Option<String>,
    pub aperture: Option<String>,
    pub iso: Option<String>,
    pub focal_length: Option<String>,
    pub gps: Option<String>,
    /// Toutes les autres balises lisibles (libellé, valeur).
    pub fields: Vec<(String, String)>,
}

pub fn read(path: &Path) -> Option<ExifInfo> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let exif = exif::Reader::new().read_from_container(&mut reader).ok()?;
    let get = |tag: exif::Tag| {
        exif.get_field(tag, exif::In::PRIMARY)
            .map(|f| f.display_value().with_unit(&exif).to_string().trim_matches('"').trim().to_string())
            .filter(|s| !s.is_empty())
    };

    let orientation = exif
        .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .unwrap_or(1);

    let camera = match (get(exif::Tag::Make), get(exif::Tag::Model)) {
        (Some(make), Some(model)) if model.starts_with(&make) => Some(model),
        (Some(make), Some(model)) => Some(format!("{make} {model}")),
        (None, Some(model)) => Some(model),
        (Some(make), None) => Some(make),
        _ => None,
    };

    let date_taken = exif
        .get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)
        .or_else(|| exif.get_field(exif::Tag::DateTime, exif::In::PRIMARY))
        .and_then(|f| match &f.value {
            exif::Value::Ascii(v) => v.first().and_then(|b| exif::DateTime::from_ascii(b).ok()),
            _ => None,
        })
        .map(|d| format_date(d.year, d.month, d.day, d.hour, d.minute));

    let gps = gps_string(&exif);

    let mut fields = Vec::new();
    for f in exif.fields() {
        if f.ifd_num != exif::In::PRIMARY {
            continue;
        }
        let value = f.display_value().with_unit(&exif).to_string();
        if value.len() > 80 || value.is_empty() {
            continue;
        }
        fields.push((f.tag.to_string(), value.trim_matches('"').to_string()));
    }

    Some(ExifInfo {
        orientation,
        date_taken,
        camera,
        lens: get(exif::Tag::LensModel),
        exposure: get(exif::Tag::ExposureTime),
        aperture: get(exif::Tag::FNumber),
        iso: get(exif::Tag::PhotographicSensitivity),
        focal_length: get(exif::Tag::FocalLength),
        gps,
        fields,
    })
}

/// Orientation EXIF seule (1 si absente).
pub fn orientation(path: &Path) -> u32 {
    let Ok(file) = File::open(path) else { return 1 };
    let mut reader = BufReader::new(file);
    exif::Reader::new()
        .read_from_container(&mut reader)
        .ok()
        .and_then(|e| {
            e.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
                .and_then(|f| f.value.get_uint(0))
        })
        .unwrap_or(1)
}

const MONTHS: [&str; 12] = [
    "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre",
    "novembre", "décembre",
];

pub fn format_date(year: u16, month: u8, day: u8, hour: u8, minute: u8) -> String {
    let m = MONTHS.get((month as usize).wrapping_sub(1)).copied().unwrap_or("?");
    format!("{day} {m} {year} · {hour:02}:{minute:02}")
}

fn gps_string(exif: &exif::Exif) -> Option<String> {
    let coord = |tag, reference| -> Option<f64> {
        let f = exif.get_field(tag, exif::In::PRIMARY)?;
        let exif::Value::Rational(ref v) = f.value else { return None };
        if v.len() < 3 {
            return None;
        }
        let deg = v[0].to_f64() + v[1].to_f64() / 60.0 + v[2].to_f64() / 3600.0;
        let r = exif.get_field(reference, exif::In::PRIMARY)?.display_value().to_string();
        Some(if r.contains('S') || r.contains('W') { -deg } else { deg })
    };
    let lat = coord(exif::Tag::GPSLatitude, exif::Tag::GPSLatitudeRef)?;
    let lon = coord(exif::Tag::GPSLongitude, exif::Tag::GPSLongitudeRef)?;
    Some(format!("{lat:.5}, {lon:.5}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn french_dates() {
        assert_eq!(super::format_date(2025, 10, 12, 7, 18), "12 octobre 2025 · 07:18");
    }
}
