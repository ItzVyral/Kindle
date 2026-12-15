//! Bibliothèque (maquette 04) et ses déclinaisons : Photos, Vidéos, Favoris,
//! Dossiers locaux. La grille est virtualisée : seules les rangées visibles
//! (plus une marge) sont construites et demandent leurs vignettes.

use super::page_padding;
use crate::app::{App, Message};
use crate::chrome::{SIDEBAR_COLLAPSED, SIDEBAR_WIDTH};
use crate::jobs;
use crate::tabs::Nav;
use crate::thumbs::{LARGE, SMALL};
use crate::ui::{self, El};
use iced::widget::{button, column, container, horizontal_space, row, scrollable, stack, text, text_input, Space};
use iced::{Alignment, Length, Padding, Task};
use kindle_core::library::{MediaItem, Query, SortOrder};
use kindle_core::media::{self, MediaKind};
use kindle_ui::icons::{icon, Icon};
use kindle_ui::style;
use kindle_ui::theme::{self, palette, size};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub enum Msg {
    Search(String),
    Kind(Option<MediaKind>),
    CycleSort,
    ToggleLayout,
    Tag(Option<String>),
    Folder(Option<PathBuf>),
    Loaded(u64, Arc<Vec<MediaItem>>, Arc<Vec<(String, usize)>>, Arc<Vec<PathBuf>>),
    Scrolled(scrollable::Viewport),
    Open(PathBuf),
    ToggleFavorite(PathBuf),
    FavoriteToggled,
    RemoveFolder(PathBuf),
    RescanAll,
    OpenFolder(PathBuf),
}

pub struct LibraryState {
    pub search: String,
    pub kind: Option<MediaKind>,
    pub favorites_only: bool,
    pub tag: Option<String>,
    pub folder: Option<PathBuf>,
    pub sort: SortOrder,
    pub list_mode: bool,
    pub items: Arc<Vec<MediaItem>>,
    pub tags: Arc<Vec<(String, usize)>>,
    pub folders: Arc<Vec<PathBuf>>,
    pub scanning: bool,
    pub loaded: bool,
    scroll_y: f32,
    viewport_h: f32,
    generation: u64,
}

impl Default for LibraryState {
    fn default() -> Self {
        Self {
            search: String::new(),
            kind: None,
            favorites_only: false,
            tag: None,
            folder: None,
            sort: SortOrder::Recent,
            list_mode: false,
            items: Arc::new(Vec::new()),
            tags: Arc::new(Vec::new()),
            folders: Arc::new(Vec::new()),
            scanning: false,
            loaded: false,
            scroll_y: 0.0,
            viewport_h: 800.0,
            generation: 0,
        }
    }
}

const CARD_MIN: f32 = 300.0;
const GAP: f32 = 16.0;
const CARD_INFO: f32 = 68.0;
const LIST_ROW: f32 = 61.0;
/// Hauteur approximative de l'en-tête au-dessus de la grille.
const HEADER_ESTIMATE: f32 = 230.0;

/// Entrée dans une page de bibliothèque : applique le filtre de la page.
pub fn enter(app: &mut App, nav: Nav) -> Task<Message> {
    let s = &mut app.library_view;
    match nav {
        Nav::Photos => {
            s.kind = Some(MediaKind::Image);
            s.favorites_only = false;
        }
        Nav::Videos => {
            s.kind = Some(MediaKind::Video);
            s.favorites_only = false;
        }
        Nav::Favorites => {
            s.favorites_only = true;
        }
        _ => {
            s.favorites_only = false;
        }
    }
    s.scroll_y = 0.0;
    reload(app)
}

pub fn enter_folders(app: &mut App) -> Task<Message> {
    reload(app)
}

/// Relance la requête courante (résultat ignoré s'il est dépassé).
pub fn reload(app: &mut App) -> Task<Message> {
    let Some(lib) = app.library.clone() else { return Task::none() };
    let s = &mut app.library_view;
    s.generation += 1;
    let generation = s.generation;
    let query = Query {
        kind: s.kind,
        text: s.search.clone(),
        tag: s.tag.clone(),
        favorites_only: s.favorites_only,
        folder: s.folder.clone(),
        sort: s.sort,
    };
    Task::perform(
        jobs::blocking(move || {
            let items = Arc::new(lib.query(&query));
            let tags = Arc::new(lib.all_tags());
            let folders = Arc::new(lib.folders());
            (items, tags, folders)
        }),
        move |(items, tags, folders)| Message::Library(Msg::Loaded(generation, items, tags, folders)),
    )
}

fn columns(app: &App) -> (usize, f32) {
    let sidebar = if app.fullscreen { 0.0 } else if app.sidebar_open { SIDEBAR_WIDTH } else { SIDEBAR_COLLAPSED };
    let width = (app.window_size.width - sidebar - 2.0 * super::PAGE_PADDING).max(CARD_MIN);
    let n = (((width + GAP) / (CARD_MIN + GAP)).floor() as usize).max(1);
    let card = (width - GAP * (n as f32 - 1.0)) / n as f32;
    (n, card)
}

fn row_height(app: &App) -> f32 {
    if app.library_view.list_mode {
        LIST_ROW
    } else {
        let (_, card) = columns(app);
        card * 158.0 / 332.0 + CARD_INFO + GAP
    }
}

/// Rangées construites : celles visibles plus une marge d'un écran.
fn visible_range(app: &App) -> (usize, usize) {
    let s = &app.library_view;
    let per_row = if s.list_mode { 1 } else { columns(app).0 };
    let rows = s.items.len().div_ceil(per_row);
    let rh = row_height(app);
    let top = (s.scroll_y - HEADER_ESTIMATE - s.viewport_h).max(0.0);
    let bottom = s.scroll_y - HEADER_ESTIMATE + 2.0 * s.viewport_h;
    let first = (top / rh).floor() as usize;
    let last = ((bottom / rh).ceil().max(0.0) as usize).min(rows);
    (first.min(rows), last.max(first.min(rows)))
}

fn request_visible(app: &mut App) -> Task<Message> {
    let per_row = if app.library_view.list_mode { 1 } else { columns(app).0 };
    let (first, last) = visible_range(app);
    let size = if app.library_view.list_mode { SMALL } else { LARGE };
    let paths: Vec<PathBuf> = app
        .library_view
        .items
        .iter()
        .skip(first * per_row)
        .take((last - first) * per_row)
        .map(|i| i.path.clone())
        .collect();
    app.thumbs.request(paths, size)
}

pub fn update(app: &mut App, msg: Msg) -> Task<Message> {
    match msg {
        Msg::Search(s) => {
            app.library_view.search = s;
            reload(app)
        }
        Msg::Kind(k) => {
            app.library_view.kind = k;
            reload(app)
        }
        Msg::CycleSort => {
            let s = &mut app.library_view;
            s.sort = match s.sort {
                SortOrder::Recent => SortOrder::Name,
                SortOrder::Name => SortOrder::Size,
                SortOrder::Size => SortOrder::Recent,
            };
            reload(app)
        }
        Msg::ToggleLayout => {
            app.library_view.list_mode = !app.library_view.list_mode;
            request_visible(app)
        }
        Msg::Tag(t) => {
            app.library_view.tag = if app.library_view.tag == t { None } else { t };
            reload(app)
        }
        Msg::Folder(f) => {
            app.library_view.folder = f;
            reload(app)
        }
        Msg::Loaded(generation, items, tags, folders) => {
            let s = &mut app.library_view;
            if generation != s.generation {
                return Task::none();
            }
            s.items = items;
            s.tags = tags;
            s.folders = folders;
            s.loaded = true;
            request_visible(app)
        }
        Msg::Scrolled(viewport) => {
            let s = &mut app.library_view;
            s.scroll_y = viewport.absolute_offset().y;
            s.viewport_h = viewport.bounds().height;
            request_visible(app)
        }
        Msg::Open(path) => {
            // Les photos s'ouvrent dans le contexte de la liste filtrée.
            if media::kind_of(&path) == Some(MediaKind::Image) {
                let siblings: Vec<PathBuf> = app
                    .library_view
                    .items
                    .iter()
                    .filter(|i| i.kind == MediaKind::Image)
                    .map(|i| i.path.clone())
                    .collect();
                if siblings.len() > 1 && app.tabs.active_nav().is_some() {
                    let lib = app.library.clone();
                    let mut t = super::photo::open(app, path.clone(), Some(siblings));
                    if let Some(lib) = lib {
                        t = Task::batch([
                            t,
                            Task::perform(jobs::blocking(move || { let _ = lib.record_recent(&path); }), |_| Message::RefreshRecents),
                        ]);
                    }
                    return t;
                }
            }
            app.open_paths(vec![path])
        }
        Msg::ToggleFavorite(path) => {
            let Some(lib) = app.library.clone() else { return Task::none() };
            Task::perform(
                jobs::blocking(move || {
                    let _ = lib.toggle_favorite(&path);
                }),
                |_| Message::Library(Msg::FavoriteToggled),
            )
        }
        Msg::FavoriteToggled => reload(app),
        Msg::RemoveFolder(path) => {
            app.settings.library_folders.retain(|f| f != &path);
            app.save_settings();
            let Some(lib) = app.library.clone() else { return Task::none() };
            if app.library_view.folder.as_ref() == Some(&path) {
                app.library_view.folder = None;
            }
            Task::perform(
                jobs::blocking(move || {
                    let _ = lib.remove_folder(&path);
                }),
                |_| Message::Library(Msg::FavoriteToggled),
            )
        }
        Msg::RescanAll => {
            let Some(lib) = app.library.clone() else { return Task::none() };
            app.library_view.scanning = true;
            let t = app.toast("Analyse de la bibliothèque…");
            Task::batch([t, Task::perform(jobs::rescan_all(lib), Message::Scanned)])
        }
        Msg::OpenFolder(path) => {
            app.library_view.folder = Some(path);
            app.library_view.kind = None;
            app.tabs.navigate(Nav::Library);
            app.library_view.favorites_only = false;
            reload(app)
        }
    }
}

// ---- Vue -------------------------------------------------------------------------

pub fn view(app: &App, nav: Nav) -> El<'_> {
    let s = &app.library_view;
    let p = palette();
    let (title, subtitle) = match nav {
        Nav::Photos => ("Photos", "Toutes vos images, triées comme vous le souhaitez."),
        Nav::Videos => ("Vidéos", "Vos films et clips, prêts à reprendre là où vous étiez."),
        Nav::Favorites => ("Favoris", "Les médias marqués d'une étoile."),
        _ => ("Bibliothèque", "Vos photos et vidéos, sans quitter vos dossiers."),
    };
    let add = ui::primary_button(Some(Icon::Plus), "Ajouter un dossier", Message::AddFolder);
    let mut col = column![
        ui::page_header(title, Some(ui::muted(subtitle).size(size::body()).into()), Some(add)),
        ui::vspace(18.0),
        search_box(&s.search),
        ui::vspace(20.0),
    ];

    // Filtres : type (Bibliothèque / Favoris), tri, disposition.
    let mut filters = row![].spacing(4).align_y(Alignment::Center);
    if matches!(nav, Nav::Library | Nav::Favorites) {
        for (label, kind) in [("Tout", None), ("Photos", Some(MediaKind::Image)), ("Vidéos", Some(MediaKind::Video))] {
            filters = filters.push(
                button(container(text(label).size(size::body()).font(theme::semibold())).center_y(Length::Fill))
                    .padding([0, 12])
                    .height(34)
                    .style(style::segment(s.kind == kind))
                    .on_press(Message::Library(Msg::Kind(kind))),
            );
        }
    }
    if let Some(folder) = &s.folder {
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| folder.display().to_string());
        filters = filters.push(ui::hspace(8.0));
        filters = filters.push(
            button(
                container(
                    row![icon(Icon::Folder, 14.0, p.accent), text(name).size(size::compact()).font(theme::semibold()), icon(Icon::Close, 10.0, p.muted)]
                        .spacing(8)
                        .align_y(Alignment::Center),
                )
                .center_y(Length::Fill),
            )
            .padding([0, 12])
            .height(30)
            .style(style::secondary_active)
            .on_press(Message::Library(Msg::Folder(None))),
        );
    }
    filters = filters.push(horizontal_space());
    filters = filters.push(ui::with_tooltip(
        button(container(row![icon(Icon::Sort, 16.0, p.text), text(s.sort.to_string()).size(size::body()).font(theme::semibold())].spacing(10).align_y(Alignment::Center)).center_y(Length::Fill))
            .padding([0, 12])
            .height(34)
            .style(style::secondary)
            .on_press(Message::Library(Msg::CycleSort)),
        "Changer le tri",
    ));
    filters = filters.push(
        button(
            container(
                row![
                    icon(if s.list_mode { Icon::List } else { Icon::GridSmall }, 16.0, p.text),
                    text(if s.list_mode { "Liste" } else { "Grille" }).size(size::body()).font(theme::semibold())
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .center_y(Length::Fill),
        )
        .padding([0, 12])
        .height(34)
        .style(style::secondary)
        .on_press(Message::Library(Msg::ToggleLayout)),
    );
    col = col.push(container(filters).padding(Padding { right: 5.0, ..Padding::ZERO }));

    if !s.tags.is_empty() {
        let mut tags = row![ui::caption("Étiquettes")].spacing(8).align_y(Alignment::Center);
        for (tag, count) in s.tags.iter() {
            let active = s.tag.as_deref() == Some(tag.as_str());
            let c = theme::tag_color(tag);
            tags = tags.push(
                button(text(format!("{tag} · {count}")).size(size::micro()).font(theme::semibold()).color(c))
                    .padding([3, 9])
                    .style(move |t, status| {
                        let mut st = style::ghost(t, status);
                        st.background = Some(style::alpha(c, if active { 0.32 } else { 0.14 }).into());
                        st.border.radius = 999.0.into();
                        st
                    })
                    .on_press(Message::Library(Msg::Tag(Some(tag.clone())))),
            );
        }
        col = col.push(ui::vspace(12.0));
        col = col.push(tags);
    }

    col = col.push(ui::vspace(14.0));
    let count = s.items.len();
    col = col.push(ui::caption(match count {
        0 => String::from("Aucun média"),
        1 => String::from("1 média"),
        n => format!("{} médias", media::group_thousands(n as u64)),
    }));
    col = col.push(ui::vspace(10.0));

    if s.items.is_empty() {
        col = col.push(empty_state(app, nav));
    } else if s.list_mode {
        col = col.push(list(app));
    } else {
        col = col.push(grid(app));
    }
    col = col.push(ui::vspace(28.0));

    scrollable(container(col).padding(page_padding()).width(Length::Fill))
        .style(style::scroll)
        .height(Length::Fill)
        .on_scroll(|v| Message::Library(Msg::Scrolled(v)))
        .into()
}

fn search_box(value: &str) -> El<'_> {
    let p = palette();
    let input = text_input("Rechercher dans la bibliothèque", value)
        .on_input(|s| Message::Library(Msg::Search(s)))
        .padding(Padding { top: 9.0, right: 12.0, bottom: 9.0, left: 38.0 })
        .size(size::body())
        .style(style::search_input);
    container(stack![input, container(icon(Icon::Search, 16.0, p.muted)).padding(Padding { left: 13.0, ..Padding::ZERO }).center_y(36)])
        .width(340)
        .into()
}

fn empty_state(app: &App, nav: Nav) -> El<'_> {
    let s = &app.library_view;
    let p = palette();
    let (title, hint) = if !s.loaded {
        ("Chargement…", "")
    } else if app.settings.library_folders.is_empty() && s.folders.is_empty() {
        ("Aucun dossier pour l'instant", "Ajoutez un dossier : Kindle y trouvera vos photos et vidéos, sans rien déplacer.")
    } else if !s.search.is_empty() {
        ("Aucun résultat", "Essayez un autre mot, ou retirez des filtres.")
    } else if nav == Nav::Favorites {
        ("Pas encore de favoris", "Marquez un média d'une étoile pour le retrouver ici.")
    } else {
        ("Rien à afficher", "Aucun média ne correspond à ces filtres.")
    };
    container(
        column![icon(Icon::FolderOpen, 28.0, p.accent), ui::heading(title), ui::muted(hint)]
            .spacing(10)
            .align_x(Alignment::Center),
    )
    .padding(40)
    .center_x(Length::Fill)
    .style(style::surface)
    .into()
}

fn grid(app: &App) -> El<'_> {
    let s = &app.library_view;
    let (n, card_w) = columns(app);
    let rows = s.items.len().div_ceil(n);
    let (first, last) = visible_range(app);
    let rh = row_height(app);
    let mut col = column![].spacing(0);
    if first > 0 {
        col = col.push(Space::with_height(first as f32 * rh));
    }
    for r in first..last {
        let mut line = row![].spacing(GAP);
        for item in s.items.iter().skip(r * n).take(n) {
            line = line.push(card(app, item, card_w));
        }
        col = col.push(container(line).padding(Padding { bottom: GAP, ..Padding::ZERO }));
    }
    if last < rows {
        col = col.push(Space::with_height((rows - last) as f32 * rh));
    }
    col.into()
}

fn card<'a>(app: &'a App, item: &'a MediaItem, width: f32) -> El<'a> {
    let p = palette();
    let image_h = width * 158.0 / 332.0;
    let r = style::r_lg();
    let thumb = ui::thumbnail(
        ui::thumb_id(&item.path, 2),
        app.thumbs.get(&item.path, LARGE).or_else(|| app.thumbs.get(&item.path, SMALL)),
        Length::Fill,
        Length::Fixed(image_h),
        [r, r, 0.0, 0.0],
    );
    let mut overlay = column![row![ui::badge(media::format_label(&item.path)), horizontal_space()].padding(12)].height(Length::Fill);
    if let (MediaKind::Video, Some(d)) = (item.kind, item.duration) {
        overlay = overlay.push(Space::with_height(Length::Fill));
        overlay = overlay.push(row![horizontal_space(), ui::badge(kindle_core::timefmt::duration(d))].padding(Padding { right: 12.0, bottom: 10.0, ..Padding::ZERO }));
    }
    let image = stack![thumb, overlay].width(Length::Fill).height(image_h);

    let mut trailing = row![].spacing(6).align_y(Alignment::Center);
    if let Some(tag) = item.tags.first() {
        trailing = trailing.push(ui::tag_chip(tag));
    } else if item.favorite {
        trailing = trailing.push(ui::tag_chip("Favori"));
    }
    trailing = trailing.push(star_button(item));
    let info = row![
        column![
            text(item.name.as_str()).size(size::body()).font(theme::semibold()).color(p.text).wrapping(text::Wrapping::None),
            text(item.subtitle()).size(size::caption()).color(p.muted),
        ]
        .spacing(6)
        .width(Length::Fill)
        .clip(true),
        trailing,
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .padding(Padding { top: 0.0, right: 14.0, bottom: 0.0, left: 14.0 })
    .height(CARD_INFO);

    button(column![image, info])
        .width(width)
        .padding(0)
        .style(style::card_button)
        .on_press(Message::Library(Msg::Open(item.path.clone())))
        .into()
}

fn star_button<'a>(item: &MediaItem) -> El<'a> {
    let p = palette();
    ui::icon_button_colored(
        Icon::Star,
        if item.favorite { "Retirer des favoris" } else { "Ajouter aux favoris" },
        Some(Message::Library(Msg::ToggleFavorite(item.path.clone()))),
        if item.favorite { p.accent } else { style::alpha(p.muted, 0.6) },
        14.0,
    )
}

fn list(app: &App) -> El<'_> {
    let s = &app.library_view;
    let p = palette();
    let (first, last) = visible_range(app);
    let mut col = column![];
    if first > 0 {
        col = col.push(Space::with_height(first as f32 * LIST_ROW));
    }
    for item in s.items.iter().skip(first).take(last - first) {
        let thumb = ui::thumbnail(ui::thumb_id(&item.path, 1), app.thumbs.get(&item.path, SMALL), Length::Fixed(66.0), Length::Fixed(44.0), [8.0; 4]);
        let mut tags = row![].spacing(6);
        for t in item.tags.iter().take(3) {
            tags = tags.push(ui::tag_chip(t));
        }
        let content = row![
            thumb,
            column![
                text(item.name.as_str()).size(size::compact()).font(theme::semibold()).color(p.text).wrapping(text::Wrapping::None),
                text(item.subtitle()).size(size::caption()).color(p.muted),
            ]
            .spacing(3)
            .width(Length::Fill)
            .clip(true),
            tags,
            text(media::human_size(item.size)).size(size::caption()).color(p.muted).width(80),
            star_button(item),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        col = col.push(
            container(
                button(container(content).center_y(Length::Fill))
                    .width(Length::Fill)
                    .height(56)
                    .padding(Padding { top: 0.0, right: 8.0, bottom: 0.0, left: 8.0 })
                    .style(style::row_button)
                    .on_press(Message::Library(Msg::Open(item.path.clone()))),
            )
            .padding(Padding { bottom: 5.0, ..Padding::ZERO }),
        );
    }
    if last < s.items.len() {
        col = col.push(Space::with_height((s.items.len() - last) as f32 * LIST_ROW));
    }
    col.into()
}

// ---- Dossiers locaux ----------------------------------------------------------------

pub fn folders_view(app: &App) -> El<'_> {
    let s = &app.library_view;
    let p = palette();
    let actions = row![
        ui::secondary_button(Some(Icon::Rotate), if s.scanning { "Analyse…" } else { "Tout réanalyser" }, (!s.scanning).then_some(Message::Library(Msg::RescanAll))),
        ui::primary_button(Some(Icon::Plus), "Ajouter un dossier", Message::AddFolder),
    ]
    .spacing(10);
    let mut col = column![
        ui::page_header(
            "Dossiers locaux",
            Some(ui::muted("Les dossiers que Kindle affiche. Vos fichiers restent à leur emplacement.").size(size::body()).into()),
            Some(actions.into()),
        ),
        ui::vspace(22.0),
    ];
    let mut folders: Vec<PathBuf> = s.folders.iter().cloned().collect();
    for f in &app.settings.library_folders {
        if !folders.contains(f) {
            folders.push(f.clone());
        }
    }
    if folders.is_empty() {
        col = col.push(empty_state(app, Nav::Folders));
    }
    let mut list = column![].spacing(8);
    for folder in folders {
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| folder.display().to_string());
        let exists = folder.exists();
        let content = row![
            container(icon(Icon::Folder, 20.0, if exists { p.accent } else { p.muted })).center(44).style(style::card),
            column![
                text(name).size(size::body()).font(theme::semibold()).color(p.text),
                text(if exists { folder.display().to_string() } else { format!("{} — introuvable", folder.display()) })
                    .size(size::caption())
                    .color(p.muted)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(4)
            .width(Length::Fill)
            .clip(true),
            ui::icon_button(Icon::FolderOpen, "Afficher dans l'Explorateur", Some(Message::Reveal(folder.clone()))),
            ui::icon_button(Icon::Trash, "Retirer de Kindle (les fichiers ne sont pas supprimés)", Some(Message::Library(Msg::RemoveFolder(folder.clone())))),
            icon(Icon::ArrowRight, 16.0, p.muted),
        ]
        .spacing(14)
        .align_y(Alignment::Center);
        list = list.push(
            button(container(content).center_y(Length::Fill))
                .width(Length::Fill)
                .height(76)
                .padding(Padding { top: 0.0, right: 20.0, bottom: 0.0, left: 16.0 })
                .style(style::card_button)
                .on_press(Message::Library(Msg::OpenFolder(folder))),
        );
    }
    col = col.push(list);
    col = col.push(ui::vspace(28.0));
    scrollable(container(col).padding(page_padding()).width(Length::Fill)).style(style::scroll).height(Length::Fill).into()
}
