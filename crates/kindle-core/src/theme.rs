//! Tokens de design chargés depuis TOML (`assets/theme/kindle.toml` par défaut).
//!
//! Ordre de résolution : variable `KINDLE_THEME`, puis `theme.toml` dans le
//! dossier de configuration, puis le thème partagé de rustyfiles, puis le
//! thème intégré. Les clés absentes reprennent la valeur intégrée.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Le thème livré avec l'application.
pub const DEFAULT_TOML: &str = include_str!("../../../assets/theme/kindle.toml");

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// `#RGB`, `#RRGGBB` ou `#RRGGBBAA`.
    pub fn parse(hex: &str) -> Option<Self> {
        let h = hex.trim().trim_start_matches('#');
        let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
        let (r, g, b, a) = match h.len() {
            3 => {
                let n = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|v| v * 17);
                (n(0)?, n(1)?, n(2)?, 255)
            }
            6 => (byte(0)?, byte(2)?, byte(4)?, 255),
            8 => (byte(0)?, byte(2)?, byte(4)?, byte(6)?),
            _ => return None,
        };
        Some(Self::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0))
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }
}

impl<'de> Deserialize<'de> for Rgba {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgba::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("couleur invalide : {s}")))
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Colors {
    pub background: Rgba,
    pub surface: Rgba,
    pub card: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub hover: Rgba,
    pub pressed: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
    pub on_accent: Rgba,
    pub overlay: Rgba,
    pub scrim: Rgba,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Space {
    pub xxs: f32,
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
    pub xxl: f32,
    pub page: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Radius {
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub pill: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Sizes {
    pub titlebar_height: f32,
    pub sidebar_width: f32,
    pub sidebar_collapsed_width: f32,
    pub tab_width: f32,
    pub tab_height: f32,
    pub nav_item_height: f32,
    pub button_height: f32,
    pub control_bar_height: f32,
    pub filmstrip_height: f32,
    pub info_panel_width: f32,
    pub thumb_width: f32,
    pub thumb_height: f32,
    pub icon: f32,
    pub icon_small: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Typography {
    pub family: String,
    pub display: String,
    pub fallback: String,
    pub title: f32,
    pub heading: f32,
    pub body: f32,
    pub compact: f32,
    pub caption: f32,
    pub micro: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Motion {
    pub fast: u64,
    pub base: u64,
    pub slow: u64,
    pub controls_hide_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IconTokens {
    pub stroke: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Tokens {
    pub name: String,
    pub color: Colors,
    #[serde(default)]
    pub tag: BTreeMap<String, Rgba>,
    pub space: Space,
    pub radius: Radius,
    pub size: Sizes,
    #[serde(rename = "type")]
    pub typography: Typography,
    pub motion: Motion,
    pub icon: IconTokens,
}

impl Default for Tokens {
    fn default() -> Self {
        toml::from_str(DEFAULT_TOML).expect("le thème intégré doit être valide")
    }
}

impl Tokens {
    /// Lit un fichier de tokens ; les clés absentes reprennent le thème intégré.
    pub fn from_file(path: &Path) -> crate::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Self::from_toml(&text)
    }

    pub fn from_toml(text: &str) -> crate::Result<Self> {
        let mut base: toml::Value = toml::from_str(DEFAULT_TOML).map_err(|e| crate::Error::Other(e.to_string()))?;
        let overlay: toml::Value = toml::from_str(text).map_err(|e| crate::Error::Other(e.to_string()))?;
        merge(&mut base, overlay);
        base.try_into().map_err(|e: toml::de::Error| crate::Error::Other(e.to_string()))
    }

    /// Couleur d'une étiquette, l'accent sinon.
    pub fn tag_color(&self, tag: &str) -> Rgba {
        self.tag
            .get(&tag.to_lowercase())
            .copied()
            .unwrap_or(self.color.accent)
    }
}

fn merge(base: &mut toml::Value, overlay: toml::Value) {
    match (base, overlay) {
        (toml::Value::Table(b), toml::Value::Table(o)) => {
            for (k, v) in o {
                match b.get_mut(&k) {
                    Some(existing) => merge(existing, v),
                    None => {
                        b.insert(k, v);
                    }
                }
            }
        }
        (b, o) => *b = o,
    }
}

/// Chemin du thème actif, selon l'ordre de résolution documenté.
pub fn active_theme_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("KINDLE_THEME").map(PathBuf::from) {
        if p.exists() {
            return Some(p);
        }
    }
    let local = crate::paths::theme_file();
    if local.exists() {
        return Some(local);
    }
    crate::paths::shared_theme_file()
}

/// Charge le thème actif, en retombant sur le thème intégré en cas d'erreur.
pub fn load() -> Tokens {
    match active_theme_path() {
        Some(path) => Tokens::from_file(&path).unwrap_or_else(|e| {
            log::warn!("thème {} ignoré : {e}", path.display());
            Tokens::default()
        }),
        None => Tokens::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_theme_matches_mockups() {
        let t = Tokens::default();
        assert_eq!(t.color.background, Rgba::parse("#12141A").unwrap());
        assert_eq!(t.color.accent, Rgba::parse("#F25F5C").unwrap());
        assert_eq!(t.radius.lg, 12.0);
        assert_eq!(t.size.sidebar_width, 196.0);
    }

    #[test]
    fn partial_override_keeps_defaults() {
        let t = Tokens::from_toml("[color]\naccent = \"#00FF00\"\n").unwrap();
        assert_eq!(t.color.accent, Rgba::new(0.0, 1.0, 0.0, 1.0));
        assert_eq!(t.color.surface, Rgba::parse("#1B1E26").unwrap());
    }

    #[test]
    fn parses_alpha() {
        let c = Rgba::parse("#12141AE6").unwrap();
        assert!((c.a - 0.902).abs() < 0.01);
        assert!(Rgba::parse("nope").is_none());
    }
}
