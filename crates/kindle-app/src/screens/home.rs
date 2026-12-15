//! Accueil (maquette 01) : carte « Configuration rapide », accès rapide,
//! récents. La carte propose les intégrations système sous forme
//! d'interrupteurs, toutes désactivées tant que l'utilisateur ne les coche pas.

use super::{page_padding, settings};
use crate::app::{App, Message};
use crate::tabs::Nav;
use crate::thumbs::SMALL;
use crate::ui::{self, El};
use iced::widget::{button, column, container, horizontal_space, row, scrollable, stack, text, Space};
use iced::{gradient, Alignment, Background, Border, Color, Length, Padding, Radians, Task};
use kindle_core::library::RecentEntry;
use kindle_core::media::MediaKind;
use kindle_core::settings::Backdrop;
use kindle_ui::icons::{icon, Icon};
use kindle_ui::style;
use kindle_ui::theme::{self, palette, size};
use kindle_ui::widgets::media_canvas::{MediaCanvas, Source, View, Zoom};
use kindle_ui::widgets::toggle;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub enum Msg {
    HeroLoaded(Option<(u32, u32, Arc<Vec<u8>>)>),
    DismissSetup,
    OpenRecent(PathBuf),
    RemoveRecent(PathBuf),
    ClearRecents,
}

#[derive(Default)]
pub struct HomeState {
    hero: Option<(u32, u32, Arc<Vec<u8>>)>,
    hero_requested: bool,
}

const HERO_ID: u64 = 0x4B49_0001;

/// L'image d'accueil est décodée hors du thread UI au premier affichage.
pub fn load_hero(app: &mut App) -> Task<Message> {
    if app.home.hero_requested {
        return Task::none();
    }
    app.home.hero_requested = true;
    Task::perform(
        crate::jobs::blocking(|| {
            let bytes = include_bytes!("../../../../assets/images/hero.jpg");
            image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg).ok().map(|i| {
                let i = i.into_rgba8();
                (i.width(), i.height(), Arc::new(i.into_raw()))
            })
        }),
        |h| Message::Home(Msg::HeroLoaded(h)),
    )
}

pub fn update(app: &mut App, msg: Msg) -> Task<Message> {
    match msg {
        Msg::HeroLoaded(h) => {
            app.home.hero = h;
            Task::none()
        }
        Msg::DismissSetup => {
            app.settings.first_run_done = true;
            app.save_settings();
            Task::none()
        }
        Msg::OpenRecent(path) => {
            if path.exists() {
                app.open_paths(vec![path])
            } else {
                let t = app.toast("Ce fichier n'existe plus : retiré des récents.");
                Task::batch([t, update(app, Msg::RemoveRecent(path))])
            }
        }
        Msg::RemoveRecent(path) => {
            let Some(lib) = app.library.clone() else { return Task::none() };
            Task::perform(
                crate::jobs::blocking(move || {
                    let _ = lib.remove_recent(&path);
                }),
                |_| Message::RefreshRecents,
            )
        }
        Msg::ClearRecents => {
            let Some(lib) = app.library.clone() else { return Task::none() };
            Task::perform(
                crate::jobs::blocking(move || {
                    let _ = lib.clear_recents();
                }),
                |_| Message::RefreshRecents,
            )
        }
    }
}

// ---- Vue ------------------------------------------------------------------------

pub fn view(app: &App) -> El<'_> {
    let mut col = column![
        ui::page_header("Accueil", Some(ui::muted("Retrouvez vos photos et reprenez vos vidéos là où vous les avez laissées.").size(size::body()).into()), None),
        ui::vspace(18.0),
    ];
    if !app.settings.first_run_done || app.settings.library_folders.is_empty() {
        col = col.push(hero(app));
        col = col.push(ui::vspace(30.0));
    }
    col = col.push(ui::heading("Accès rapide"));
    col = col.push(ui::vspace(14.0));
    col = col.push(
        row![
            quick_card(Icon::CardFilm, "Ouvrir une vidéo", "Lire un fichier local", Message::OpenDialog(Some(MediaKind::Video))),
            quick_card(Icon::CardImage, "Ouvrir une photo", "Parcourir vos images", Message::OpenDialog(Some(MediaKind::Image))),
            quick_card(Icon::CardGrid, "Bibliothèque", "Voir tous vos médias", Message::Navigate(Nav::Library)),
        ]
        .spacing(16),
    );
    col = col.push(ui::vspace(30.0));
    col = col.push(
        row![
            ui::heading("Récents"),
            horizontal_space(),
            button(text("Voir la bibliothèque").size(size::compact()).font(theme::semibold()))
                .padding([2, 25])
                .style(style::link)
                .on_press(Message::Navigate(Nav::Library)),
        ]
        .align_y(Alignment::Center),
    );
    col = col.push(ui::vspace(10.0));
    col = col.push(recent_list(app, 5, false));
    col = col.push(ui::vspace(28.0));

    scrollable(container(col).padding(page_padding()).width(Length::Fill))
        .style(style::scroll)
        .height(Length::Fill)
        .into()
}

/// Page « Récents » (raccourci de la barre latérale).
pub fn recents_view(app: &App) -> El<'_> {
    let clear: Option<El> = (!app.recents.is_empty()).then(|| {
        ui::secondary_button(Some(Icon::Trash), "Effacer l'historique", Some(Message::Home(Msg::ClearRecents)))
    });
    let col = column![
        ui::page_header("Récents", Some(ui::muted("Les derniers médias ouverts, du plus récent au plus ancien.").size(size::body()).into()), clear),
        ui::vspace(22.0),
        recent_list(app, usize::MAX, true),
        ui::vspace(28.0),
    ];
    scrollable(container(col).padding(page_padding()).width(Length::Fill))
        .style(style::scroll)
        .height(Length::Fill)
        .into()
}

fn hero(app: &App) -> El<'_> {
    let p = palette();
    let radius = style::r_lg();
    let background: El = match &app.home.hero {
        Some(h) => {
            let source = Source::Image {
                key: HERO_ID,
                width: h.0,
                height: h.1,
                pixels: h.2.clone(),
            };
            let view = View { zoom: Zoom::Fill, radii: [radius; 4], background: p.surface, allow_upscale: true, checkerboard: false, ..View::default() };
            iced::widget::shader(MediaCanvas::<Message>::new(HERO_ID, source, view)).width(Length::Fill).height(Length::Fill).into()
        }
        None => container(Space::new(Length::Fill, Length::Fill)).style(style::surface).into(),
    };
    let shade = Color::from_rgb8(0x09, 0x0B, 0x10);
    // Dégradés de la maquette : horizontal (0.98 → 0) et vertical (0 → 0.48).
    let horizontal = container(Space::new(Length::Fill, Length::Fill)).style(move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2))
                .add_stop(0.0, Color { a: 0.98, ..shade })
                .add_stop(1.0, Color { a: 0.0, ..shade })
                .into(),
        )),
        border: Border { radius: radius.into(), ..Default::default() },
        ..Default::default()
    });
    let vertical = container(Space::new(Length::Fill, Length::Fill)).style(move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(Radians(std::f32::consts::PI))
                .add_stop(0.0, Color { a: 0.0, ..shade })
                .add_stop(1.0, Color { a: 0.48, ..shade })
                .into(),
        )),
        border: Border { radius: radius.into(), ..Default::default() },
        ..Default::default()
    });

    let chip = container(text("PREMIERS PAS").size(size::micro()).font(theme::semibold()).color(p.hover))
        .padding([4, 8])
        .style(|_| container::Style {
            background: Some(style::mix(Color { a: 0.9, ..palette().background }, palette().accent, 0.18).into()),
            border: Border { radius: 999.0.into(), ..Default::default() },
            ..Default::default()
        });
    let left = column![
        chip,
        ui::vspace(18.0),
        text("Configuration rapide").size(26).font(theme::display()).color(p.text),
        ui::vspace(12.0),
        text("Choisissez les dossiers que Kindle doit afficher.\nVos fichiers restent à leur emplacement.")
            .size(size::body())
            .color(Color { a: 0.92, ..p.text })
            .line_height(text::LineHeight::Absolute(17.0.into())),
        ui::vspace(22.0),
        ui::primary_button(Some(Icon::Plus), "Ajouter un dossier", Message::AddFolder),
    ]
    .padding(Padding { top: 24.0, left: 24.0, ..Padding::ZERO });

    let mut content = row![left, horizontal_space()];
    if !app.settings.first_run_done {
        content = content.push(container(setup_panel(app)).center_y(Length::Fill).padding(Padding { right: 24.0, ..Padding::ZERO }));
    }
    container(stack![background, horizontal, vertical, content])
        .width(Length::Fill)
        .height(224)
        .into()
}

/// Panneau d'intégrations système : rien n'est activé sans accord.
fn setup_panel(app: &App) -> El<'_> {
    let p = palette();
    let s = &app.settings;
    let line = |label: &'static str, hint: &'static str, on: bool, f: fn(bool) -> Message| -> El<'static> {
        row![
            column![
                text(label).size(size::compact()).font(theme::semibold()).color(palette().text),
                text(hint).size(size::micro()).color(palette().muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            toggle(on).on_toggle(f),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into()
    };
    let close = button(container(icon(Icon::Close, 12.0, p.muted)).center(Length::Fill))
        .width(22)
        .height(22)
        .padding(0)
        .style(style::ghost)
        .on_press(Message::Home(Msg::DismissSetup));
    let panel = column![
        row![text("Intégration à Windows").size(size::compact()).font(theme::semibold()).color(p.text), horizontal_space(), close]
            .align_y(Alignment::Center),
        line("Lecteur par défaut", "Ouvrir photos et vidéos avec Kindle", s.default_player, |v| {
            Message::Settings(settings::Msg::DefaultPlayer(v))
        }),
        line("Démarrer avec Windows", "Ouverture instantanée des fichiers", s.start_with_windows, |v| {
            Message::Settings(settings::Msg::Autostart(v))
        }),
        line("Verre dépoli (HyperGlass)", "Fond Mica translucide", s.backdrop.is_glass(), |v| {
            Message::Settings(settings::Msg::Backdrop(if v { Backdrop::Mica } else { Backdrop::Opaque }))
        }),
    ]
    .spacing(12);
    container(panel)
        .width(300)
        .padding([14, 16])
        .style(|_| container::Style {
            background: Some(Color { a: 0.78, ..palette().background }.into()),
            border: Border { radius: style::r_lg().into(), color: Color { a: 0.08, ..Color::WHITE }, width: 1.0 },
            ..Default::default()
        })
        .into()
}

fn quick_card<'a>(ic: Icon, title: &'a str, subtitle: &'a str, msg: Message) -> El<'a> {
    let p = palette();
    let icon_box = container(icon(ic, 20.0, p.accent)).center(44).style(style::card);
    let content = row![
        icon_box,
        column![
            text(title).size(size::body()).font(theme::semibold()).color(p.text),
            text(subtitle).size(size::compact()).color(p.muted),
        ]
        .spacing(4)
        .width(Length::Fill),
        icon(Icon::ArrowRight, 16.0, p.muted),
    ]
    .spacing(16)
    .align_y(Alignment::Center);
    button(container(content).center_y(Length::Fill))
        .width(Length::Fill)
        .height(96)
        .padding(Padding { top: 0.0, right: 20.0, bottom: 0.0, left: 16.0 })
        .style(style::card_button)
        .on_press(msg)
        .into()
}

/// Lignes de récents : vignette 66 × 44, titre, sous-titre, date, action.
fn recent_list(app: &App, limit: usize, removable: bool) -> El<'_> {
    if app.recents.is_empty() {
        return container(ui::muted("Les médias que vous ouvrez apparaîtront ici.").size(size::body()))
            .padding([18, 16])
            .width(Length::Fill)
            .style(style::surface)
            .into();
    }
    let now = kindle_core::timefmt::now_unix();
    let mut col = column![].spacing(5);
    for entry in app.recents.iter().take(limit) {
        col = col.push(recent_row(app, entry, now, removable));
    }
    col.into()
}

fn recent_row<'a>(app: &'a App, entry: &'a RecentEntry, now: i64, removable: bool) -> El<'a> {
    let p = palette();
    let item = &entry.item;
    let thumb = ui::thumbnail(
        ui::thumb_id(&item.path, 1),
        app.thumbs.get(&item.path, SMALL),
        Length::Fixed(66.0),
        Length::Fixed(44.0),
        [8.0; 4],
    );
    let progress = app.progress.get(&item.path).copied();
    let mut info = column![
        text(item.name.as_str()).size(size::compact()).font(theme::semibold()).color(p.text).wrapping(text::Wrapping::None),
        text(item.subtitle()).size(size::caption()).color(p.muted),
    ]
    .spacing(3)
    .width(Length::Fill);
    if let Some(f) = progress {
        info = info.push(progress_line(f));
    }
    let action = icon(if item.kind == MediaKind::Video { Icon::PlaySmall } else { Icon::ChevronRight }, 16.0, p.muted);
    let mut content = row![
        thumb,
        container(info).clip(true).width(Length::Fill),
        text(kindle_core::timefmt::relative_day(entry.opened, now)).size(size::caption()).color(p.muted).width(110),
        container(action).center_x(28),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if removable {
        content = content.push(ui::icon_button_colored(
            Icon::Close,
            "Retirer des récents",
            Some(Message::Home(Msg::RemoveRecent(item.path.clone()))),
            p.muted,
            12.0,
        ));
    }
    button(container(content).center_y(Length::Fill))
        .width(Length::Fill)
        .height(56)
        .padding(Padding { top: 0.0, right: 12.0, bottom: 0.0, left: 8.0 })
        .style(style::row_button)
        .on_press(Message::Home(Msg::OpenRecent(item.path.clone())))
        .into()
}

/// Fine barre de reprise de lecture sous le titre.
fn progress_line<'a>(fraction: f32) -> El<'a> {
    let p = palette();
    let w = 120.0;
    container(
        container(Space::new(Length::Fixed(w * fraction.clamp(0.0, 1.0)), 2))
            .style(move |_| container::Style { background: Some(p.accent.into()), border: Border { radius: 1.0.into(), ..Default::default() }, ..Default::default() }),
    )
    .width(w)
    .height(2)
    .style(move |_| container::Style { background: Some(p.border.into()), border: Border { radius: 1.0.into(), ..Default::default() }, ..Default::default() })
    .into()
}
