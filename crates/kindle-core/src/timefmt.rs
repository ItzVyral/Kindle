//! Formatage des durées et des dates relatives.

/// `272.4` → `"04:32"`, `3872.0` → `"1:04:32"`.
pub fn duration(seconds: f64) -> String {
    let total = if seconds.is_finite() && seconds > 0.0 { seconds.floor() as u64 } else { 0 };
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Date relative à la française pour la liste « Récents ».
pub fn relative_day(unix_secs: i64, now_secs: i64) -> String {
    let day = |t: i64| t.div_euclid(86_400);
    let diff = day(now_secs) - day(unix_secs);
    match diff {
        i64::MIN..=0 => "Aujourd’hui".into(),
        1 => "Hier".into(),
        2..=6 => format!("Il y a {diff} jours"),
        7..=13 => "La semaine dernière".into(),
        14..=59 => format!("Il y a {} semaines", diff / 7),
        _ => format!("Il y a {} mois", diff / 30),
    }
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_durations() {
        assert_eq!(duration(272.4), "04:32");
        assert_eq!(duration(648.0), "10:48");
        assert_eq!(duration(3872.0), "1:04:32");
        assert_eq!(duration(f64::NAN), "00:00");
    }

    #[test]
    fn relative_days() {
        let now = 1_000 * 86_400 + 3600;
        assert_eq!(relative_day(now - 60, now), "Aujourd’hui");
        assert_eq!(relative_day(now - 86_400, now), "Hier");
        assert_eq!(relative_day(now - 3 * 86_400, now), "Il y a 3 jours");
    }
}
