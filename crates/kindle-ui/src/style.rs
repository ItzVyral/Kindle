//! Styles iced alignés sur les maquettes : rayons 10–12 px, aucune bordure
//! dure, accent corail, survol doux.

use crate::theme::{palette, tokens};
use iced::border::Radius;
use iced::widget::slider as sl;
use iced::widget::{button, container, pick_list, scrollable, text_input};
use iced::{overlay, Border, Color, Shadow, Theme, Vector};

fn radius(r: f32) -> Radius {
    Radius::from(r)
}

pub fn r_sm() -> f32 {
    tokens().radius.sm
}
pub fn r_md() -> f32 {
    tokens().radius.md
}
pub fn r_lg() -> f32 {
    tokens().radius.lg
}

/// Mélange linéaire de deux couleurs.
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

fn soft_shadow() -> Shadow {
    Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.28), offset: Vector::new(0.0, 6.0), blur_radius: 18.0 }
}

// ---- Conteneurs -------------------------------------------------------------

pub fn window(_: &Theme) -> container::Style {
    let p = palette();
    container::Style { background: Some(p.window_background().into()), text_color: Some(p.text), ..Default::default() }
}

pub fn titlebar(_: &Theme) -> container::Style {
    let p = palette();
    container::Style { background: Some(p.surface.into()), ..Default::default() }
}

pub fn sidebar(_: &Theme) -> container::Style {
    let p = palette();
    container::Style { background: Some(p.background.into()), ..Default::default() }
}

/// Séparateur 1 px.
pub fn divider(_: &Theme) -> container::Style {
    container::Style { background: Some(palette().border.into()), ..Default::default() }
}

/// Panneau de surface (cartes d'accès rapide, filmstrip, panneau infos).
pub fn surface(_: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(p.surface.into()),
        border: Border { radius: radius(r_lg()), ..Default::default() },
        ..Default::default()
    }
}

/// Carte interne (`#20242D`), boîtes d'icônes.
pub fn card(_: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(p.card.into()),
        border: Border { radius: radius(r_md()), ..Default::default() },
        ..Default::default()
    }
}

/// Barre flottante au-dessus de la vidéo.
pub fn overlay_bar(_: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(p.overlay.into()),
        border: Border { radius: radius(r_lg()), ..Default::default() },
        shadow: soft_shadow(),
        text_color: Some(p.text),
    }
}

/// Infobulle et menus contextuels.
pub fn popover(_: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(mix(p.card, p.surface, 0.3).into()),
        border: Border { radius: radius(r_md()), color: p.border, width: 1.0 },
        shadow: soft_shadow(),
        text_color: Some(p.text),
    }
}

pub fn tooltip(_: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(p.card.into()),
        border: Border { radius: radius(8.0), color: p.border, width: 1.0 },
        shadow: soft_shadow(),
        text_color: Some(p.text),
    }
}

/// Pastille d'étiquette colorée (« Paysage » sur fond vert sombre).
pub fn chip(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(alpha(color, 0.16).into()),
        border: Border { radius: radius(999.0), ..Default::default() },
        text_color: Some(color),
        ..Default::default()
    }
}

/// Badge de format/durée posé sur une vignette (« MP4 », « 10:48 »).
pub fn badge(_: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(alpha(p.background, 0.86).into()),
        border: Border { radius: radius(6.0), ..Default::default() },
        text_color: Some(p.text),
        ..Default::default()
    }
}

/// Fond assombri derrière une boîte de dialogue.
pub fn scrim(_: &Theme) -> container::Style {
    container::Style { background: Some(palette().scrim.into()), ..Default::default() }
}

pub fn dialog(_: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(p.surface.into()),
        border: Border { radius: radius(r_lg()), color: p.border, width: 1.0 },
        shadow: Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.45), offset: Vector::new(0.0, 12.0), blur_radius: 40.0 },
        text_color: Some(p.text),
    }
}

/// Indicateur actif : fine barre corail à gauche.
pub fn active_indicator(_: &Theme) -> container::Style {
    container::Style {
        background: Some(palette().accent.into()),
        border: Border { radius: radius(1.5), ..Default::default() },
        ..Default::default()
    }
}

/// Contour corail de la miniature sélectionnée.
pub fn selected_outline(_: &Theme) -> container::Style {
    container::Style {
        border: Border { radius: radius(r_sm() + 2.0), color: palette().accent, width: 2.0 },
        ..Default::default()
    }
}

pub fn dot(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(color.into()),
        border: Border { radius: radius(999.0), ..Default::default() },
        ..Default::default()
    }
}

/// Toast de notification.
pub fn toast(_: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(p.card.into()),
        border: Border { radius: radius(r_md()), color: p.border, width: 1.0 },
        shadow: soft_shadow(),
        text_color: Some(p.text),
    }
}

// ---- Boutons ------------------------------------------------------------------

/// Bouton corail principal (« Ajouter un dossier »).
pub fn primary(_: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let bg = match status {
        button::Status::Hovered => p.hover,
        button::Status::Pressed => p.pressed,
        button::Status::Disabled => alpha(p.accent, 0.4),
        button::Status::Active => p.accent,
    };
    button::Style {
        background: Some(bg.into()),
        text_color: p.on_accent,
        border: Border { radius: radius(r_md()), ..Default::default() },
        shadow: Shadow::default(),
    }
}

/// Bouton secondaire sur fond carte (« Infos », « 100 % », « Rotation »).
pub fn secondary(_: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let bg = match status {
        button::Status::Hovered => mix(p.card, p.text, 0.06),
        button::Status::Pressed => mix(p.card, p.background, 0.4),
        _ => p.card,
    };
    button::Style {
        background: Some(bg.into()),
        text_color: if matches!(status, button::Status::Disabled) { p.muted } else { p.text },
        border: Border { radius: radius(r_md()), ..Default::default() },
        shadow: Shadow::default(),
    }
}

/// Bouton secondaire « enfoncé » (bascule active).
pub fn secondary_active(_: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let bg = match status {
        button::Status::Hovered => mix(p.card, p.accent, 0.22),
        button::Status::Pressed => mix(p.card, p.accent, 0.1),
        _ => mix(p.card, p.accent, 0.16),
    };
    button::Style {
        background: Some(bg.into()),
        text_color: p.hover,
        border: Border { radius: radius(r_md()), ..Default::default() },
        shadow: Shadow::default(),
    }
}

/// Bouton transparent (icônes, onglets inactifs de filtre).
pub fn ghost(_: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let bg = match status {
        button::Status::Hovered => Some(alpha(p.text, 0.06).into()),
        button::Status::Pressed => Some(alpha(p.text, 0.03).into()),
        _ => None,
    };
    button::Style {
        background: bg,
        text_color: if matches!(status, button::Status::Disabled) { alpha(p.muted, 0.5) } else { p.text },
        border: Border { radius: radius(r_md()), ..Default::default() },
        shadow: Shadow::default(),
    }
}

/// Bouton-icône sur la vidéo (fond sombre translucide, ex. flèches).
pub fn on_media(_: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let a = match status {
        button::Status::Hovered => 0.92,
        button::Status::Pressed => 0.75,
        _ => 0.82,
    };
    button::Style {
        background: Some(alpha(p.background, a).into()),
        text_color: p.text,
        border: Border { radius: radius(r_md()), ..Default::default() },
        shadow: Shadow::default(),
    }
}

/// Item de navigation de la barre latérale.
pub fn nav_item(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let p = palette();
        let bg = match (active, status) {
            (true, _) => Some(p.card.into()),
            (false, button::Status::Hovered) => Some(alpha(p.card, 0.6).into()),
            (false, button::Status::Pressed) => Some(alpha(p.card, 0.8).into()),
            _ => None,
        };
        button::Style {
            background: bg,
            text_color: if active { p.text } else { p.muted },
            border: Border { radius: radius(r_md()), ..Default::default() },
            shadow: Shadow::default(),
        }
    }
}

/// Onglet de la barre de titre.
pub fn tab(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let p = palette();
        let bg = match (active, status) {
            (true, _) => Some(p.card.into()),
            (false, button::Status::Hovered) => Some(alpha(p.card, 0.55).into()),
            _ => None,
        };
        button::Style {
            background: bg,
            text_color: if active { p.text } else { p.muted },
            border: Border { radius: radius(r_md()), ..Default::default() },
            shadow: Shadow::default(),
        }
    }
}

/// Filtre segmenté (« Tout / Photos / Vidéos »).
pub fn segment(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let p = palette();
        let bg = match (active, status) {
            (true, _) => Some(p.card.into()),
            (false, button::Status::Hovered) => Some(alpha(p.card, 0.5).into()),
            _ => None,
        };
        button::Style {
            background: bg,
            text_color: p.text,
            border: Border { radius: radius(r_md()), ..Default::default() },
            shadow: Shadow::default(),
        }
    }
}

/// Boutons de fenêtre Windows 11 (fermer devient rouge au survol).
pub fn window_control(close: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let p = palette();
        let (bg, fg) = match (close, status) {
            (true, button::Status::Hovered) => (Some(Color::from_rgb8(0xC4, 0x2B, 0x1C).into()), Color::WHITE),
            (true, button::Status::Pressed) => (Some(Color::from_rgb8(0xC8, 0x3C, 0x31).into()), Color::WHITE),
            (false, button::Status::Hovered) => (Some(alpha(p.text, 0.07).into()), p.text),
            (false, button::Status::Pressed) => (Some(alpha(p.text, 0.04).into()), p.text),
            _ => (None, p.muted),
        };
        button::Style { background: bg, text_color: fg, border: Border::default(), shadow: Shadow::default() }
    }
}

/// Carte cliquable (accès rapide, ligne de récents, vignette de bibliothèque).
pub fn card_button(_: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let bg = match status {
        button::Status::Hovered => mix(p.surface, p.text, 0.035),
        button::Status::Pressed => mix(p.surface, p.background, 0.3),
        _ => p.surface,
    };
    button::Style {
        background: Some(bg.into()),
        text_color: p.text,
        border: Border { radius: radius(r_lg()), ..Default::default() },
        shadow: Shadow::default(),
    }
}

pub fn row_button(_: &Theme, status: button::Status) -> button::Style {
    let mut s = card_button(&Theme::Dark, status);
    s.border.radius = radius(r_md());
    s
}

/// Lien texte corail (« Voir la bibliothèque »).
pub fn link(_: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    button::Style {
        background: None,
        text_color: match status {
            button::Status::Hovered => p.hover,
            button::Status::Pressed => p.pressed,
            _ => p.accent,
        },
        border: Border::default(),
        shadow: Shadow::default(),
    }
}

/// Miniature de la pellicule.
pub fn thumb(_: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    button::Style {
        background: Some(match status {
            button::Status::Hovered => alpha(p.text, 0.05),
            _ => Color::TRANSPARENT,
        }
        .into()),
        text_color: p.muted,
        border: Border { radius: radius(r_sm() + 2.0), ..Default::default() },
        shadow: Shadow::default(),
    }
}

/// Élément de menu.
pub fn menu_item(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let p = palette();
        let bg = match status {
            button::Status::Hovered | button::Status::Pressed => Some(alpha(p.text, 0.07).into()),
            _ if selected => Some(alpha(p.accent, 0.12).into()),
            _ => None,
        };
        button::Style {
            background: bg,
            text_color: if selected { p.hover } else { p.text },
            border: Border { radius: radius(8.0), ..Default::default() },
            shadow: Shadow::default(),
        }
    }
}

// ---- Champs -------------------------------------------------------------------

pub fn search_input(_: &Theme, status: text_input::Status) -> text_input::Style {
    let p = palette();
    let border = match status {
        text_input::Status::Focused => Border { radius: radius(r_md()), color: alpha(p.accent, 0.6), width: 1.0 },
        _ => Border { radius: radius(r_md()), ..Default::default() },
    };
    text_input::Style {
        background: (if matches!(status, text_input::Status::Hovered) { mix(p.surface, p.text, 0.03) } else { p.surface }).into(),
        border,
        icon: p.muted,
        placeholder: p.muted,
        value: p.text,
        selection: alpha(p.accent, 0.35),
    }
}

pub fn pick(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    let p = palette();
    pick_list::Style {
        text_color: p.text,
        placeholder_color: p.muted,
        handle_color: p.text,
        background: (match status {
            pick_list::Status::Hovered | pick_list::Status::Opened => mix(p.card, p.text, 0.06),
            _ => p.card,
        })
        .into(),
        border: Border { radius: radius(r_md()), ..Default::default() },
    }
}

pub fn menu(_: &Theme) -> overlay::menu::Style {
    let p = palette();
    overlay::menu::Style {
        background: mix(p.card, p.surface, 0.3).into(),
        border: Border { radius: radius(r_md()), color: p.border, width: 1.0 },
        text_color: p.text,
        selected_text_color: p.text,
        selected_background: alpha(p.accent, 0.22).into(),
    }
}

pub fn scroll(_: &Theme, status: scrollable::Status) -> scrollable::Style {
    let p = palette();
    let hovered = matches!(status, scrollable::Status::Hovered { .. } | scrollable::Status::Dragged { .. });
    let rail = scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            color: if hovered { alpha(p.muted, 0.5) } else { alpha(p.muted, 0.22) },
            border: Border { radius: radius(999.0), ..Default::default() },
        },
    };
    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
    }
}

/// Curseur de réglage (luminosité, volume).
pub fn slider(_: &Theme, status: sl::Status) -> sl::Style {
    let p = palette();
    let handle = match status {
        sl::Status::Hovered | sl::Status::Dragged => p.hover,
        _ => p.accent,
    };
    sl::Style {
        rail: sl::Rail {
            backgrounds: (p.accent.into(), p.border.into()),
            width: 4.0,
            border: Border { radius: radius(2.0), ..Default::default() },
        },
        handle: sl::Handle {
            shape: sl::HandleShape::Circle { radius: 6.0 },
            background: handle.into(),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
}
