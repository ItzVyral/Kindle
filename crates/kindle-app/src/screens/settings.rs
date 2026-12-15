//! Paramètres (maquette 05). Toutes les intégrations système sont
//! réversibles ici ; aucune n'est active sans accord explicite.

use super::page_padding;
use crate::app::{App, Message};
use crate::platform;
use crate::ui::{self, El};
use iced::widget::{button, column, container, horizontal_space, pick_list, row, scrollable, stack, text, Space};
use iced::{Alignment, Length, Padding, Task};
use kindle_core::settings::{Backdrop, StartScreen, ThemeChoice};
use kindle_core::thumbs::CacheStats;
use kindle_ui::icons::{icon, Icon};
use kindle_ui::style;
use kindle_ui::theme::{self, palette, size};
use kindle_ui::widgets::toggle;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    General,
    Lecture,
    Bibliotheque,
    Raccourcis,
}

impl Section {
    const ALL: [Section; 4] = [Section::General, Section::Lecture, Section::Bibliotheque, Section::Raccourcis];
    fn label(self) -> &'static str {
        match self {
            Section::General => "Général",
            Section::Lecture => "Lecture",
            Section::Bibliotheque => "Bibliothèque",
            Section::Raccourcis => "Raccourcis",
        }
    }
    fn icon(self) -> Icon {
        match self {
            Section::General => Icon::Gear,
            Section::Lecture => Icon::PlaySmall,
            Section::Bibliotheque => Icon::Grid,
            Section::Raccourcis => Icon::Sidebar,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Section(Section),
    Theme(ThemeChoice),
    SidebarAtStartup(bool),
    ReduceMotion(bool),
    Backdrop(Backdrop),
    Resume(bool),
    Autoplay(bool),
    StartScreen(StartScreen),
    HardwareDecoding(bool),
    SubtitleScale(Percent),
    Slideshow(Seconds),
    Preload(Count),
    PickScreenshotDir,
    ScreenshotDir(Option<PathBuf>),
    DefaultPlayer(bool),
    DefaultPlayerDone(bool, Result<(), String>),
    OpenDefaultApps,
    Autostart(bool),
    AutostartDone(bool, Result<(), String>),
    Smtc(bool),
    SingleInstance(bool),
    CacheStats(Option<CacheStats>),
    ClearCache,
    CacheCleared,
    OpenThemeFile,
    ReloadTheme,
}

/// Valeurs affichées dans les listes déroulantes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Percent(pub u32);
impl std::fmt::Display for Percent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} %", self.0)
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seconds(pub u64);
impl std::fmt::Display for Seconds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} s", self.0)
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Count(pub usize);
impl std::fmt::Display for Count {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            0 => f.write_str("Aucune"),
            n => write!(f, "{n} de chaque côté"),
        }
    }
}

#[derive(Default)]
pub struct SettingsState {
    pub section: Section,
    pub cache: Option<CacheStats>,
    theme_mtime: Option<SystemTime>,
}

pub fn enter(app: &mut App) -> Task<Message> {
    let Some(cache) = app.thumbs.cache() else { return Task::none() };
    Task::perform(crate::jobs::blocking(move || cache.stats().ok()), |s| Message::Settings(Msg::CacheStats(s)))
}

/// Recharge le thème à chaud si le fichier TOML a changé (appelé chaque seconde).
pub fn watch_theme(app: &mut App) {
    let Some(path) = kindle_core::theme::active_theme_path() else { return };
    let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    if mtime.is_some() && app.settings_view.theme_mtime.is_some() && mtime != app.settings_view.theme_mtime {
        kindle_ui::theme::set_tokens(kindle_core::theme::load());
        log::info!("thème rechargé depuis {}", path.display());
    }
    app.settings_view.theme_mtime = mtime;
}

pub fn apply_backdrop(app: &mut App) -> Task<Message> {
    let b = app.settings.backdrop;
    if let Some(raw) = app.main_raw {
        platform::set_backdrop(raw, b);
    }
    crate::glass::set_enabled(app, b.is_glass())
}

pub fn update(app: &mut App, msg: Msg) -> Task<Message> {
    let mut save = true;
    let task = match msg {
        Msg::Section(s) => {
            app.settings_view.section = s;
            save = false;
            if s == Section::Bibliotheque {
                enter(app)
            } else {
                Task::none()
            }
        }
        Msg::Theme(t) => {
            app.settings.theme = t;
            Task::none()
        }
        Msg::SidebarAtStartup(v) => {
            app.settings.sidebar_at_startup = v;
            Task::none()
        }
        Msg::ReduceMotion(v) => {
            app.settings.reduce_motion = v;
            kindle_ui::anim::set_reduced_motion(v);
            Task::none()
        }
        Msg::Backdrop(b) => {
            app.settings.backdrop = b;
            apply_backdrop(app)
        }
        Msg::Resume(v) => {
            app.settings.resume_playback = v;
            Task::none()
        }
        Msg::Autoplay(v) => {
            app.settings.autoplay_next = v;
            Task::none()
        }
        Msg::StartScreen(s) => {
            app.settings.start_screen = s;
            Task::none()
        }
        Msg::HardwareDecoding(v) => {
            app.settings.hardware_decoding = v;
            app.video.set_hardware_decoding(v);
            Task::none()
        }
        Msg::SubtitleScale(Percent(p)) => {
            app.settings.subtitle_scale = p as f64 / 100.0;
            app.video.set_subtitle_scale(app.settings.subtitle_scale);
            Task::none()
        }
        Msg::Slideshow(Seconds(s)) => {
            app.settings.slideshow_seconds = s;
            Task::none()
        }
        Msg::Preload(Count(n)) => {
            app.settings.preload_neighbors = n;
            Task::none()
        }
        Msg::PickScreenshotDir => {
            save = false;
            Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .set_title("Dossier des captures d'écran")
                        .pick_folder()
                        .await
                        .map(|f| f.path().to_path_buf())
                },
                |d| Message::Settings(Msg::ScreenshotDir(d)),
            )
        }
        Msg::ScreenshotDir(d) => {
            if d.is_some() {
                app.settings.screenshot_dir = d;
            }
            Task::none()
        }
        Msg::DefaultPlayer(on) => {
            save = false;
            Task::perform(
                crate::jobs::blocking(move || {
                    if on {
                        platform::register_default_player()
                    } else {
                        platform::unregister_default_player()
                    }
                }),
                move |r| Message::Settings(Msg::DefaultPlayerDone(on, r)),
            )
        }
        Msg::DefaultPlayerDone(on, result) => match result {
            Ok(()) => {
                app.settings.default_player = on;
                if on {
                    platform::open_default_apps_settings();
                    app.toast("Kindle est déclaré. Choisissez-le dans « Applications par défaut ».")
                } else {
                    app.toast("Associations de fichiers retirées.")
                }
            }
            Err(e) => {
                save = false;
                app.toast(format!("Impossible de modifier les associations : {e}"))
            }
        },
        Msg::OpenDefaultApps => {
            save = false;
            platform::open_default_apps_settings();
            Task::none()
        }
        Msg::Autostart(on) => {
            save = false;
            Task::perform(crate::jobs::blocking(move || platform::set_autostart(on)), move |r| {
                Message::Settings(Msg::AutostartDone(on, r))
            })
        }
        Msg::AutostartDone(on, result) => match result {
            Ok(()) => {
                app.settings.start_with_windows = on;
                Task::none()
            }
            Err(e) => {
                save = false;
                app.toast(format!("Démarrage automatique impossible : {e}"))
            }
        },
        Msg::Smtc(on) => {
            app.settings.smtc = on;
            if on {
                if app.media_controls.is_none() {
                    app.media_controls = crate::platform::media_keys::SystemMedia::new(app.main_raw);
                }
            } else {
                app.media_controls = None;
            }
            Task::none()
        }
        Msg::SingleInstance(on) => {
            app.settings.single_instance = on;
            app.toast("Pris en compte au prochain lancement.")
        }
        Msg::CacheStats(s) => {
            save = false;
            app.settings_view.cache = s;
            Task::none()
        }
        Msg::ClearCache => {
            save = false;
            let Some(cache) = app.thumbs.cache() else { return Task::none() };
            Task::perform(
                crate::jobs::blocking(move || {
                    let _ = cache.clear();
                }),
                |_| Message::Settings(Msg::CacheCleared),
            )
        }
        Msg::CacheCleared => {
            save = false;
            let t = app.toast("Cache des vignettes vidé.");
            Task::batch([t, enter(app)])
        }
        Msg::OpenThemeFile => {
            save = false;
            let path = kindle_core::paths::theme_file();
            if !path.exists() {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(&path, kindle_core::theme::DEFAULT_TOML);
            }
            let _ = open::that_detached(&path);
            Task::none()
        }
        Msg::ReloadTheme => {
            save = false;
            kindle_ui::theme::set_tokens(kindle_core::theme::load());
            app.toast("Thème rechargé.")
        }
    };
    if save {
        app.save_settings();
    }
    task
}

// ---- Vue ---------------------------------------------------------------------------

pub fn view(app: &App) -> El<'_> {
    let s = &app.settings_view;
    let p = palette();

    let mut nav = column![].spacing(7);
    for section in Section::ALL {
        let active = s.section == section;
        let b = button(
            row![
                icon(section.icon(), 16.0, if active { p.accent } else { p.muted }),
                text(section.label())
                    .size(size::body())
                    .font(if active { theme::semibold() } else { theme::body() })
                    .color(if active { p.text } else { p.muted }),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .height(42)
        .padding(Padding { left: 11.0, ..Padding::ZERO })
        .style(style::nav_item(active))
        .on_press(Message::Settings(Msg::Section(section)));
        nav = nav.push(container(b).center_y(42));
    }
    let nav_panel = container(nav).width(204).padding(8).style(style::surface);

    let body: El = match s.section {
        Section::General => general(app),
        Section::Lecture => lecture(app),
        Section::Bibliotheque => bibliotheque(app),
        Section::Raccourcis => raccourcis(),
    };
    let right = column![body, ui::vspace(36.0), ui::caption("Kindle · Version 1.0"), ui::vspace(28.0)].width(Length::Fill);

    let col = column![
        ui::page_header("Paramètres", Some(ui::muted("Personnalisez Kindle et choisissez comment lire vos médias.").size(size::body()).into()), None),
        ui::vspace(18.0),
        row![nav_panel, right].spacing(28),
    ];
    scrollable(container(col).padding(page_padding()).width(Length::Fill)).style(style::scroll).height(Length::Fill).into()
}

fn group<'a>(title: &'a str, subtitle: &'a str, rows: Vec<El<'a>>) -> El<'a> {
    let mut list = column![];
    let n = rows.len();
    for (i, r) in rows.into_iter().enumerate() {
        list = list.push(r);
        if i + 1 < n {
            list = list.push(container(ui::divider()).padding([0, 16]));
        }
    }
    column![
        ui::heading(title),
        ui::vspace(5.0),
        ui::caption(subtitle),
        ui::vspace(14.0),
        container(list).style(style::surface).width(Length::Fill),
    ]
    .into()
}

fn setting_row<'a>(title: &'a str, description: impl text::IntoFragment<'a>, control: El<'a>) -> El<'a> {
    let p = palette();
    container(
        row![
            column![
                text(title).size(size::body()).font(theme::semibold()).color(p.text),
                text(description).size(size::caption()).color(p.muted),
            ]
            .spacing(5)
            .width(Length::Fill),
            control,
        ]
        .spacing(16)
        .align_y(Alignment::Center),
    )
    .padding(Padding { top: 0.0, right: 16.0, bottom: 0.0, left: 16.0 })
    .height(67)
    .center_y(67)
    .into()
}

fn switch<'a>(on: bool, f: fn(bool) -> Msg) -> El<'a> {
    toggle(on).on_toggle(move |v| Message::Settings(f(v))).into()
}

/// Liste déroulante façon maquette : chevron à gauche du libellé.
fn dropdown<'a, T>(options: Vec<T>, selected: T, f: impl Fn(T) -> Msg + 'a) -> El<'a>
where
    T: ToString + PartialEq + Clone + 'a,
{
    let p = palette();
    let pick = pick_list(options, Some(selected), move |v| Message::Settings(f(v)))
        .handle(pick_list::Handle::None)
        .padding(Padding { top: 8.0, right: 16.0, bottom: 8.0, left: 36.0 })
        .text_size(size::body())
        .font(theme::semibold())
        .style(style::pick)
        .menu_style(style::menu);
    stack![pick, container(icon(Icon::ChevronDown, 14.0, p.text)).padding(Padding { left: 15.0, ..Padding::ZERO }).center_y(34)].into()
}

fn general(app: &App) -> El<'_> {
    let s = &app.settings;
    column![
        group(
            "Apparence",
            "L'interface reste discrète pour donner la priorité au contenu.",
            vec![
                setting_row("Thème", "Choisissez la couleur de l'interface.", dropdown(ThemeChoice::ALL.to_vec(), s.theme, Msg::Theme)),
                setting_row("Barre latérale au démarrage", "Gardez les raccourcis visibles à l'ouverture.", switch(s.sidebar_at_startup, Msg::SidebarAtStartup)),
                setting_row("Réduire les animations", "Limitez les transitions et les effets de mouvement.", switch(s.reduce_motion, Msg::ReduceMotion)),
                setting_row("Verre dépoli (HyperGlass)", "Fond translucide inspiré de Mica et Acrylic.", dropdown(Backdrop::ALL.to_vec(), s.backdrop, Msg::Backdrop)),
                setting_row(
                    "Fichier de thème",
                    "Couleurs, rayons et espacements en TOML, appliqués sans redémarrer.",
                    row![
                        ui::secondary_button(None, "Recharger", Some(Message::Settings(Msg::ReloadTheme))),
                        ui::secondary_button(Some(Icon::FolderOpen), "Modifier", Some(Message::Settings(Msg::OpenThemeFile))),
                    ]
                    .spacing(8)
                    .into(),
                ),
            ],
        ),
        ui::vspace(32.0),
        group(
            "Lecture et fichiers",
            "Réglages appliqués à vos médias locaux.",
            vec![
                setting_row("Reprendre la lecture", "Mémorisez la position pour chaque vidéo.", switch(s.resume_playback, Msg::Resume)),
                setting_row("Lecture automatique suivante", "Lancez la vidéo suivante à la fin de la lecture.", switch(s.autoplay_next, Msg::Autoplay)),
                setting_row("Ouvrir par défaut", "Choisissez l'écran affiché au lancement.", dropdown(StartScreen::ALL.to_vec(), s.start_screen, Msg::StartScreen)),
            ],
        ),
        ui::vspace(32.0),
        group(
            "Intégration à Windows",
            "Rien n'est activé sans votre accord ; tout est réversible ici.",
            vec![
                setting_row(
                    "Lecteur par défaut",
                    "Associe photos et vidéos à Kindle (Windows vous demandera de confirmer).",
                    row![
                        ui::with_tooltip(
                            ui::icon_button_colored(Icon::ArrowRight, "", Some(Message::Settings(Msg::OpenDefaultApps)), palette().muted, 16.0),
                            "Ouvrir « Applications par défaut »",
                        ),
                        switch(s.default_player, Msg::DefaultPlayer),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into(),
                ),
                setting_row("Démarrer avec Windows", "Kindle reste prêt en arrière-plan pour ouvrir vos fichiers instantanément.", switch(s.start_with_windows, Msg::Autostart)),
                setting_row("Contrôles multimédia de Windows", "Touches multimédia, panneau du volume et écran de verrouillage.", switch(s.smtc, Msg::Smtc)),
                setting_row("Une seule fenêtre", "Les fichiers ouverts ensuite rejoignent la session en cours.", switch(s.single_instance, Msg::SingleInstance)),
            ],
        ),
    ]
    .into()
}

fn lecture(app: &App) -> El<'_> {
    let s = &app.settings;
    let screenshot_dir = s.screenshot_dir();
    let subtitle_percent = Percent((s.subtitle_scale * 100.0).round() as u32);
    column![
        group(
            "Vidéo",
            "Décodage, sous-titres et captures.",
            vec![
                setting_row(
                    "Décodage matériel",
                    "D3D11VA / NVDEC selon votre carte graphique ; désactivez en cas d'artefacts.",
                    switch(s.hardware_decoding, Msg::HardwareDecoding),
                ),
                setting_row(
                    "Taille des sous-titres",
                    "S'applique aux sous-titres texte (SRT, ASS).",
                    dropdown([75, 90, 100, 115, 130, 150, 175, 200].map(Percent).to_vec(), subtitle_percent, Msg::SubtitleScale),
                ),
                setting_row(
                    "Dossier des captures",
                    screenshot_dir.display().to_string(),
                    ui::secondary_button(Some(Icon::FolderOpen), "Modifier", Some(Message::Settings(Msg::PickScreenshotDir))),
                ),
            ],
        ),
        ui::vspace(32.0),
        group(
            "Photos",
            "Diaporama et préchargement.",
            vec![
                setting_row(
                    "Durée du diaporama",
                    "Temps d'affichage de chaque photo.",
                    dropdown([2, 3, 4, 5, 8, 10, 15].map(Seconds).to_vec(), Seconds(s.slideshow_seconds), Msg::Slideshow),
                ),
                setting_row(
                    "Préchargement",
                    "Photos voisines décodées à l'avance pour un passage instantané.",
                    dropdown((0..=4).map(Count).collect(), Count(s.preload_neighbors), Msg::Preload),
                ),
            ],
        ),
    ]
    .into()
}

fn bibliotheque(app: &App) -> El<'_> {
    let cache = match &app.settings_view.cache {
        Some(c) => format!("{} vignettes · {}", kindle_core::media::group_thousands(c.entries as u64), kindle_core::media::human_size(c.bytes)),
        None => "Calcul…".to_string(),
    };
    let folders = app.settings.library_folders.len();
    column![
        group(
            "Dossiers",
            "Kindle lit vos dossiers sans rien déplacer.",
            vec![
                setting_row(
                    "Dossiers suivis",
                    match folders {
                        0 => "Aucun dossier".to_string(),
                        1 => "1 dossier".to_string(),
                        n => format!("{n} dossiers"),
                    },
                    row![
                        ui::secondary_button(None, "Gérer", Some(Message::Navigate(crate::tabs::Nav::Folders))),
                        ui::primary_button(Some(Icon::Plus), "Ajouter", Message::AddFolder),
                    ]
                    .spacing(8)
                    .into(),
                ),
            ],
        ),
        ui::vspace(32.0),
        group(
            "Stockage",
            "Les vignettes sont gardées sur disque pour un affichage instantané.",
            vec![
                setting_row("Cache des vignettes", cache, ui::secondary_button(Some(Icon::Trash), "Vider", Some(Message::Settings(Msg::ClearCache)))),
                setting_row(
                    "Historique",
                    "Liste des médias récemment ouverts.",
                    ui::secondary_button(Some(Icon::Trash), "Effacer", Some(Message::Home(super::home::Msg::ClearRecents))),
                ),
            ],
        ),
    ]
    .into()
}

fn raccourcis<'a>() -> El<'a> {
    let p = palette();
    let mut col = column![];
    for (i, (title, items)) in crate::shortcuts::HELP.iter().enumerate() {
        if i > 0 {
            col = col.push(ui::vspace(32.0));
        }
        let mut rows: Vec<El> = Vec::new();
        for (keys, action) in items.iter() {
            let mut caps = row![].spacing(6).align_y(Alignment::Center);
            for k in keys.split(" / ") {
                caps = caps.push(
                    container(text(k).size(size::caption()).font(theme::semibold()).color(p.text))
                        .padding([4, 9])
                        .style(style::card),
                );
            }
            rows.push(
                container(row![text(*action).size(size::body()).color(p.text).width(Length::Fill), caps].align_y(Alignment::Center))
                    .padding([0, 16])
                    .height(48)
                    .center_y(48)
                    .into(),
            );
        }
        col = col.push(group(title, "", rows));
    }
    col.push(Space::with_height(0)).into()
}

#[allow(dead_code)]
fn spacer<'a>() -> El<'a> {
    horizontal_space().into()
}
