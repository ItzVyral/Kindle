//! Palette et polices globales, dérivées des tokens TOML.
//!
//! Les styles iced sont des fonctions sans contexte : la palette vit donc
//! dans un état global léger, remplacé d'un bloc quand le thème est rechargé.

use iced::font::Weight;
use iced::{Color, Font};
use kindle_core::theme::{Rgba, Tokens};
use parking_lot::RwLock;
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub background: Color,
    pub surface: Color,
    pub card: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub hover: Color,
    pub pressed: Color,
    pub success: Color,
    pub warning: Color,
    pub on_accent: Color,
    pub overlay: Color,
    pub scrim: Color,
    /// Fond Mica/Acrylic actif : les grands aplats deviennent translucides.
    pub glass: bool,
}

pub fn color(c: Rgba) -> Color {
    Color::from_rgba(c.r, c.g, c.b, c.a)
}

impl Palette {
    pub fn from_tokens(t: &Tokens, glass: bool) -> Self {
        let c = &t.color;
        let mut p = Palette {
            background: color(c.background),
            surface: color(c.surface),
            card: color(c.card),
            border: color(c.border),
            text: color(c.text),
            muted: color(c.muted),
            accent: color(c.accent),
            hover: color(c.hover),
            pressed: color(c.pressed),
            success: color(c.success),
            warning: color(c.warning),
            on_accent: color(c.on_accent),
            overlay: color(c.overlay),
            scrim: color(c.scrim),
            glass,
        };
        if glass {
            p.background.a = 0.0;
            p.surface.a = 0.55;
            p.card.a = 0.72;
        }
        p
    }

    /// Fond de la fenêtre (transparent en mode verre : DWM dessine dessous).
    pub fn window_background(&self) -> Color {
        self.background
    }
}

struct State {
    tokens: Arc<Tokens>,
    palette: Palette,
}

fn state() -> &'static RwLock<State> {
    static STATE: OnceLock<RwLock<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        let tokens = Tokens::default();
        let palette = Palette::from_tokens(&tokens, false);
        RwLock::new(State { tokens: Arc::new(tokens), palette })
    })
}

/// Palette courante (copie bon marché).
pub fn palette() -> Palette {
    state().read().palette
}

pub fn tokens() -> Arc<Tokens> {
    state().read().tokens.clone()
}

/// Installe de nouveaux tokens (chargement ou rechargement à chaud).
pub fn set_tokens(tokens: Tokens) {
    let mut s = state().write();
    let glass = s.palette.glass;
    s.palette = Palette::from_tokens(&tokens, glass);
    s.tokens = Arc::new(tokens);
}

pub fn set_glass(glass: bool) {
    let mut s = state().write();
    s.palette = Palette::from_tokens(&s.tokens, glass);
}

/// Couleur d'une étiquette (pastilles « Paysage », « Voyage »…).
pub fn tag_color(tag: &str) -> Color {
    color(state().read().tokens.tag_color(tag))
}

// ---- Polices ----------------------------------------------------------------

struct Fonts {
    body: Font,
    display: Font,
}

static FONTS: OnceLock<Fonts> = OnceLock::new();

/// Résout les familles de polices une fois pour toutes (au démarrage).
///
/// Segoe UI Variable est livrée avec Windows 11 ; sous Windows 10 ou ailleurs
/// on retombe sur la police de repli des tokens (Inter), puis sur Segoe UI.
pub fn init_fonts(tokens: &Tokens) {
    let t = &tokens.typography;
    let pick = |name: &str| -> &'static str {
        let available = font_available(name);
        let chosen = if available {
            name.to_string()
        } else if font_available(&t.fallback) {
            t.fallback.clone()
        } else {
            "Segoe UI".to_string()
        };
        Box::leak(chosen.into_boxed_str())
    };
    let _ = FONTS.set(Fonts { body: Font::with_name(pick(&t.family)), display: Font::with_name(pick(&t.display)) });
}

fn font_available(name: &str) -> bool {
    if cfg!(windows) {
        let fonts = std::path::Path::new(&std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
        let local = std::env::var("LOCALAPPDATA")
            .map(|l| std::path::PathBuf::from(l).join("Microsoft\\Windows\\Fonts"))
            .ok();
        let file = match name {
            n if n.starts_with("Segoe UI Variable") => "SegUIVar.ttf",
            "Segoe UI" => "segoeui.ttf",
            "Inter" => "Inter-Regular.ttf",
            _ => return true,
        };
        fonts.join(file).exists()
            || local.as_ref().is_some_and(|l| l.join(file).exists())
            || (name == "Inter" && (fonts.join("Inter.ttf").exists() || fonts.join("InterVariable.ttf").exists()))
    } else {
        name != "Segoe UI Variable"
    }
}

/// Police du corps de texte.
pub fn body() -> Font {
    FONTS.get().map(|f| f.body).unwrap_or(Font::with_name("Segoe UI"))
}

/// Corps de texte semi-gras (titres, libellés actifs).
pub fn semibold() -> Font {
    Font { weight: Weight::Semibold, ..body() }
}

pub fn bold() -> Font {
    Font { weight: Weight::Bold, ..body() }
}

/// Police d'affichage (grands titres).
pub fn display() -> Font {
    Font { weight: Weight::Semibold, ..FONTS.get().map(|f| f.display).unwrap_or(body()) }
}

/// Thème iced de base (couleurs par défaut des widgets non stylés).
pub fn iced_theme() -> iced::Theme {
    let p = palette();
    iced::Theme::custom(
        "Kindle".to_string(),
        iced::theme::Palette {
            background: p.background,
            text: p.text,
            primary: p.accent,
            success: p.success,
            danger: p.accent,
        },
    )
}

/// Tailles typographiques des tokens.
pub mod size {
    use super::tokens;
    pub fn title() -> f32 {
        tokens().typography.title
    }
    pub fn heading() -> f32 {
        tokens().typography.heading
    }
    pub fn body() -> f32 {
        tokens().typography.body
    }
    pub fn compact() -> f32 {
        tokens().typography.compact
    }
    pub fn caption() -> f32 {
        tokens().typography.caption
    }
    pub fn micro() -> f32 {
        tokens().typography.micro
    }
}
