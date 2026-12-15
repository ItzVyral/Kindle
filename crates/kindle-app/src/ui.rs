//! Petits constructeurs d'éléments récurrents, fidèles aux maquettes.

use crate::app::Message;
use iced::widget::{button, column, container, horizontal_space, row, text, tooltip, Space};
use iced::{Alignment, Color, Element, Length, Padding};
use kindle_ui::icons::{icon, Icon};
use kindle_ui::style;
use kindle_ui::theme::{self, palette, size};
use kindle_ui::widgets::media_canvas::{MediaCanvas, Source, View, Zoom};

pub type El<'a> = Element<'a, Message>;

// ---- Texte ----------------------------------------------------------------

pub fn title<'a>(s: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(s).size(size::title()).font(theme::display()).color(palette().text).line_height(text::LineHeight::Absolute(28.0.into()))
}

pub fn heading<'a>(s: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(s).size(size::heading()).font(theme::semibold()).color(palette().text)
}

pub fn muted<'a>(s: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(s).size(size::compact()).font(theme::body()).color(palette().muted)
}

pub fn caption<'a>(s: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(s).size(size::caption()).font(theme::body()).color(palette().muted)
}

/// Libellé de section en capitales (« ESPACE DE TRAVAIL »).
pub fn overline<'a>(s: &str) -> iced::widget::Text<'a> {
    text(s.to_uppercase()).size(size::micro()).font(theme::semibold()).color(palette().muted)
}

// ---- Mise en page -------------------------------------------------------------

/// En-tête de page : titre, sous-titre, actions à droite.
pub fn page_header<'a>(t: impl text::IntoFragment<'a>, subtitle: Option<El<'a>>, actions: Option<El<'a>>) -> El<'a> {
    let mut left = column![title(t)].spacing(6);
    if let Some(s) = subtitle {
        left = left.push(s);
    }
    let mut r = row![left].align_y(Alignment::Start);
    if let Some(a) = actions {
        r = r.push(horizontal_space()).push(a);
    }
    r.into()
}

/// Fil d'Ariane « Photos / Alpes / Lac de l'Aube.jpg ».
pub fn breadcrumb<'a>(parts: Vec<String>) -> El<'a> {
    let mut r = row![].spacing(8).align_y(Alignment::Center);
    let n = parts.len();
    for (i, p) in parts.into_iter().enumerate() {
        r = r.push(muted(p));
        if i + 1 < n {
            r = r.push(muted("/"));
        }
    }
    r.into()
}

pub fn vspace<'a>(h: f32) -> El<'a> {
    Space::with_height(Length::Fixed(h)).into()
}

pub fn hspace<'a>(w: f32) -> El<'a> {
    Space::with_width(Length::Fixed(w)).into()
}

pub fn divider<'a>() -> El<'a> {
    container(Space::new(Length::Fill, Length::Fixed(1.0)))
        .style(style::divider)
        .width(Length::Fill)
        .height(1)
        .into()
}

// ---- Boutons ----------------------------------------------------------------------

/// Bouton corail « + Ajouter un dossier ».
pub fn primary_button<'a>(ic: Option<Icon>, label: &'a str, msg: Message) -> El<'a> {
    let p = palette();
    let mut content = row![].spacing(8).align_y(Alignment::Center);
    if let Some(i) = ic {
        content = content.push(icon(i, 16.0, p.on_accent));
    }
    content = content.push(text(label).size(size::body()).font(theme::semibold()).color(p.on_accent));
    button(container(content).center_y(Length::Fill))
        .padding(Padding::from([0, 16]))
        .height(36)
        .style(style::primary)
        .on_press(msg)
        .into()
}

/// Bouton secondaire avec icône et libellé (« ⓘ Infos »).
pub fn secondary_button<'a>(ic: Option<Icon>, label: impl text::IntoFragment<'a>, msg: Option<Message>) -> El<'a> {
    let p = palette();
    let mut content = row![].spacing(8).align_y(Alignment::Center);
    if let Some(i) = ic {
        content = content.push(icon(i, 16.0, p.text));
    }
    content = content.push(text(label).size(size::body()).font(theme::semibold()));
    button(container(content).center_y(Length::Fill))
        .padding(Padding::from([0, 14]))
        .height(36)
        .style(style::secondary)
        .on_press_maybe(msg)
        .into()
}

pub fn toggle_button<'a>(ic: Icon, label: impl text::IntoFragment<'a>, active: bool, msg: Message) -> El<'a> {
    let p = palette();
    let content = row![icon(ic, 16.0, if active { p.hover } else { p.text }), text(label).size(size::body()).font(theme::semibold())]
        .spacing(8)
        .align_y(Alignment::Center);
    button(container(content).center_y(Length::Fill))
        .padding(Padding::from([0, 14]))
        .height(36)
        .style(if active { style::secondary_active } else { style::secondary })
        .on_press(msg)
        .into()
}

/// Bouton-icône carré transparent avec infobulle.
pub fn icon_button<'a>(ic: Icon, tip: &'a str, msg: Option<Message>) -> El<'a> {
    icon_button_colored(ic, tip, msg, palette().text, 18.0)
}

pub fn icon_button_colored<'a>(ic: Icon, tip: &'a str, msg: Option<Message>, color: Color, sz: f32) -> El<'a> {
    let b = button(container(icon(ic, sz, color)).center(Length::Fill))
        .width(34)
        .height(34)
        .padding(0)
        .style(style::ghost)
        .on_press_maybe(msg);
    with_tooltip(b, tip)
}

pub fn with_tooltip<'a>(content: impl Into<El<'a>>, tip: &'a str) -> El<'a> {
    if tip.is_empty() {
        return content.into();
    }
    tooltip(content, container(caption(tip).color(palette().text)).padding([6, 10]).style(style::tooltip), tooltip::Position::Top)
        .gap(6)
        .into()
}

/// Pastille d'étiquette colorée.
pub fn tag_chip<'a>(tag: &str) -> El<'a> {
    let c = theme::tag_color(tag);
    container(text(tag.to_string()).size(size::micro()).font(theme::semibold()).color(c))
        .padding([3, 9])
        .style(style::chip(c))
        .into()
}

/// Badge sombre sur vignette (« MP4 », « 10:48 »).
pub fn badge<'a>(s: String) -> El<'a> {
    container(text(s).size(size::micro()).font(theme::semibold()).color(palette().text))
        .padding([3, 8])
        .style(style::badge)
        .into()
}

// ---- Vignettes -------------------------------------------------------------------

/// Vignette arrondie remplissant sa zone (rendu par la toile GPU).
pub fn thumbnail<'a>(id: u64, thumb: Option<&crate::thumbs::ThumbEntry>, w: Length, h: Length, radii: [f32; 4]) -> El<'a> {
    let p = palette();
    match thumb {
        Some(t) => {
            let source = Source::Image { key: t.key, width: t.width, height: t.height, pixels: t.pixels.clone() };
            let view = View {
                zoom: Zoom::Fill,
                radii,
                background: p.card,
                allow_upscale: true,
                checkerboard: false,
                ..View::default()
            };
            iced::widget::shader(MediaCanvas::<Message>::new(id, source, view)).width(w).height(h).into()
        }
        None => container(Space::new(Length::Fill, Length::Fill))
            .width(w)
            .height(h)
            .style(move |_t| container::Style {
                background: Some(p.card.into()),
                border: iced::Border { radius: iced::border::Radius { top_left: radii[0], top_right: radii[1], bottom_right: radii[2], bottom_left: radii[3] }, ..Default::default() },
                ..Default::default()
            })
            .into(),
    }
}

/// Toile de vignette sans état : id stable dérivé du chemin et de l'usage.
pub fn thumb_id(path: &std::path::Path, slot: u64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    slot.hash(&mut h);
    h.finish() | (1 << 63)
}
