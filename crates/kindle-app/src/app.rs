//! État global, messages et boucle iced (daemon multi-fenêtres).
//!
//! Fenêtres : la fenêtre principale (barre de titre intégrée, onglets,
//! barre latérale) et, à la demande, la fenêtre Picture-in-Picture toujours
//! au premier plan. Rien de lent ne s'exécute dans `update` : décodages,
//! accès disque et boîtes de dialogue passent par des `Task` (voir `jobs`).

use crate::platform::media_keys::{MediaKey, SystemMedia};
use crate::screens::{self, home, library, photo, settings as settings_screen, video};
use crate::tabs::{Nav, Page, Tabs};
use crate::thumbs::ThumbStore;
use crate::{bus, chrome, glass, ipc, jobs, platform, shortcuts, Args};
use iced::widget::{column, container, row, stack};
use iced::{event, keyboard, time, window, Element, Length, Size, Subscription, Task};
use kindle_core::library::{Library, RecentEntry};
use kindle_core::media::{self, MediaKind};
use kindle_core::settings::{Settings, StartScreen};
use kindle_core::thumbs::{Thumb, ThumbCache};
use kindle_core::video::ThumbResult;
use kindle_ui::style;
use kindle_ui::theme::palette;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub enum Message {
    // ---- Fenêtres
    MainOpened(window::Id),
    MainRaw(u64),
    Window(window::Id, window::Event),
    Key(keyboard::Key, keyboard::Modifiers),
    Maximized(bool),
    ScaleFactor(f32),
    Minimize,
    CloseMain,
    CloseConfirmed(bool),
    MaxButtonHover(bool),
    ToggleFullscreen,
    ExitFullscreen,

    // ---- Système
    Ipc(Vec<PathBuf>),
    MediaKey(MediaKey),
    LibraryReady(Option<Arc<Library>>),
    CacheReady(Option<Arc<ThumbCache>>),
    Heartbeat(Instant),
    Frame(Instant),

    // ---- Navigation
    Navigate(Nav),
    SelectTab(usize),
    CloseTab(usize),
    ToggleSidebar,
    ToggleSection(usize),

    // ---- Ouverture de médias
    OpenDialog(Option<MediaKind>),
    Open(Vec<PathBuf>),
    AddFolder,
    FolderPicked(Option<PathBuf>),
    Scanned(Result<usize, String>),
    RecentsLoaded((Arc<Vec<RecentEntry>>, jobs::Progress)),
    RefreshRecents,

    // ---- Vignettes
    ThumbReady(PathBuf, u32, Option<Arc<Thumb>>),
    VideoThumbCached(PathBuf, u32, Option<Arc<Thumb>>),
    VideoThumbRendered(Arc<ThumbResult>),
    MediaInfo(PathBuf, Option<u32>, Option<u32>, Option<f64>),

    // ---- Écrans
    Home(home::Msg),
    Library(library::Msg),
    Settings(settings_screen::Msg),
    Photo(u64, photo::Msg),
    Video(video::Msg),
    Glass(glass::Msg),

    // ---- Divers
    ToastExpired(u64),
    Reveal(PathBuf),
    Noop,
}

pub struct Toast {
    pub id: u64,
    pub text: String,
}

pub struct App {
    pub started: Instant,
    pub main: Option<window::Id>,
    pub main_raw: Option<u64>,
    pub pip: Option<window::Id>,
    pub settings: Settings,
    pub library: Option<Arc<Library>>,
    pub thumbs: ThumbStore,
    pub tabs: Tabs,
    pub sidebar_open: bool,
    pub sections_collapsed: [bool; 2],
    pub max_hover: bool,
    pub maximized: bool,
    pub fullscreen: bool,
    pub window_size: Size,
    pub scale_factor: f32,
    pub modifiers: keyboard::Modifiers,
    pub recents: Arc<Vec<RecentEntry>>,
    pub progress: jobs::Progress,
    pub home: home::HomeState,
    pub library_view: library::LibraryState,
    pub settings_view: settings_screen::SettingsState,
    pub video: video::VideoScreen,
    pub media_controls: Option<SystemMedia>,
    pub glass: glass::Glass,
    pub toasts: Vec<Toast>,
    next_toast: u64,
    pending_open: Vec<PathBuf>,
    resident: bool,
    pending_library: Option<PathBuf>,
}

/// Point d'entrée appelé par `main`.
pub fn run(args: Args, settings: Settings, server: Option<ipc::Server>, started: Instant) -> iced::Result {
    if let Some(s) = server {
        s.spawn();
    }
    iced::daemon(App::title, App::update, App::view)
        .subscription(App::subscription)
        .theme(|_, _| kindle_ui::theme::iced_theme())
        .style(|_, _| iced::daemon::Appearance { background_color: palette().window_background(), text_color: palette().text })
        .default_font(kindle_ui::theme::body())
        .antialiasing(true)
        .run_with(move || App::new(args, settings, started))
}

fn window_icon() -> Option<window::Icon> {
    let bytes = include_bytes!("../../../assets/logo/kindle-256.png");
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    window::icon::from_rgba(img.into_raw(), w, h).ok()
}

impl App {
    fn new(args: Args, settings: Settings, started: Instant) -> (Self, Task<Message>) {
        let start_nav = match settings.start_screen {
            StartScreen::Bibliotheque => Nav::Library,
            _ => Nav::Home,
        };
        let mut app = App {
            started,
            main: None,
            main_raw: None,
            pip: None,
            sidebar_open: settings.sidebar_at_startup,
            library: None,
            thumbs: ThumbStore::new(None),
            tabs: Tabs::new(start_nav),
            sections_collapsed: [false; 2],
            max_hover: false,
            maximized: settings.window_maximized,
            fullscreen: false,
            window_size: Size::new(settings.window_width.max(880.0), settings.window_height.max(560.0)),
            scale_factor: 1.0,
            modifiers: keyboard::Modifiers::default(),
            recents: Arc::new(Vec::new()),
            progress: Default::default(),
            home: home::HomeState::default(),
            library_view: library::LibraryState::default(),
            settings_view: settings_screen::SettingsState::default(),
            video: video::VideoScreen::new(),
            media_controls: None,
            glass: glass::Glass::default(),
            toasts: Vec::new(),
            next_toast: 1,
            pending_open: args.paths.clone(),
            resident: args.background,
            pending_library: args.library.clone(),
            settings,
        };
        kindle_ui::theme::set_glass(false);
        if let Some(from) = &args.from {
            log::info!("ouvert depuis {from}");
        }
        // L'état réel du registre fait foi (l'utilisateur a pu le changer ailleurs).
        app.settings.start_with_windows = platform::autostart_enabled();

        let mut tasks = vec![
            Task::perform(
                jobs::blocking(|| match Library::open_default() {
                    Ok(l) => Some(Arc::new(l)),
                    Err(e) => {
                        log::error!("bibliothèque indisponible : {e}");
                        None
                    }
                }),
                Message::LibraryReady,
            ),
            Task::perform(
                jobs::blocking(|| match ThumbCache::open_default() {
                    Ok(c) => Some(Arc::new(c)),
                    Err(e) => {
                        log::error!("cache de vignettes indisponible : {e}");
                        None
                    }
                }),
                Message::CacheReady,
            ),
        ];
        tasks.push(home::load_hero(&mut app));
        // Démarrage avec Windows : on reste résident sans fenêtre.
        if !args.background || !args.paths.is_empty() {
            tasks.push(app.open_main_window());
        }
        (app, Task::batch(tasks))
    }

    fn open_main_window(&mut self) -> Task<Message> {
        if let Some(id) = self.main {
            return window::gain_focus(id);
        }
        let (id, open) = window::open(window::Settings {
            size: self.window_size,
            min_size: Some(Size::new(880.0, 560.0)),
            position: window::Position::Centered,
            icon: window_icon(),
            // Caché jusqu'à l'installation de la barre de titre intégrée :
            // pas de flash de la légende Windows.
            visible: false,
            exit_on_close_request: false,
            platform_specific: window::settings::PlatformSpecific {
                drag_and_drop: true,
                skip_taskbar: false,
                undecorated_shadow: true,
            },
            ..Default::default()
        });
        self.main = Some(id);
        open.map(Message::MainOpened)
    }

    fn title(&self, id: window::Id) -> String {
        if Some(id) == self.pip {
            return format!("{} — Kindle", self.video.title());
        }
        match &self.tabs.active().page {
            Page::Nav(Nav::Home) => "Kindle".to_string(),
            Page::Nav(n) => format!("{} — Kindle", n.title()),
            Page::Viewer(v) => format!("{} — Kindle", v.file_name()),
            Page::Player => format!("{} — Kindle", self.video.title()),
        }
    }

    // ---- Notifications -----------------------------------------------------

    pub fn toast(&mut self, text: impl Into<String>) -> Task<Message> {
        let id = self.next_toast;
        self.next_toast += 1;
        self.toasts.push(Toast { id, text: text.into() });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
        Task::perform(tokio::time::sleep(Duration::from_millis(3200)), move |_| Message::ToastExpired(id))
    }

    pub fn save_settings(&self) {
        if let Err(e) = self.settings.save() {
            log::warn!("enregistrement des paramètres : {e}");
        }
    }

    // ---- Ouverture ---------------------------------------------------------

    /// Ouvre des fichiers ou dossiers : les vidéos rejoignent la file du
    /// lecteur, la première image ouvre une visionneuse sur son dossier.
    pub fn open_paths(&mut self, paths: Vec<PathBuf>) -> Task<Message> {
        if self.main.is_none() {
            self.pending_open.extend(paths);
            return self.open_main_window();
        }
        let mut images = Vec::new();
        let mut videos = Vec::new();
        let mut subtitles = Vec::new();
        let mut unsupported = 0;
        for p in paths {
            if p.is_dir() {
                images.extend(kindle_core::folder::list_dir(&p, Some(MediaKind::Image)).unwrap_or_default());
                videos.extend(kindle_core::folder::list_dir(&p, Some(MediaKind::Video)).unwrap_or_default());
                continue;
            }
            match media::kind_of(&p) {
                Some(MediaKind::Image) => images.push(p),
                Some(MediaKind::Video) => videos.push(p),
                None => {
                    let ext = media::extension(&p).unwrap_or_default();
                    if media::SUBTITLE_EXTENSIONS.contains(&ext.as_str()) {
                        subtitles.push(p);
                    } else {
                        unsupported += 1;
                    }
                }
            }
        }
        let mut tasks = Vec::new();
        if unsupported > 0 {
            tasks.push(self.toast(if unsupported == 1 {
                "Ce format n'est pas pris en charge.".to_string()
            } else {
                format!("{unsupported} fichiers ignorés : format non pris en charge.")
            }));
        }
        for s in subtitles {
            tasks.push(video::update(self, video::Msg::SubtitlePicked(Some(s))));
        }
        let mut opened = Vec::new();
        if !videos.is_empty() {
            opened.extend(videos.iter().cloned());
            tasks.push(video::open(self, videos));
        }
        if let Some(first) = images.first().cloned() {
            opened.push(first.clone());
            tasks.push(photo::open(self, first, if images.len() > 1 { Some(images) } else { None }));
        }
        if let Some(lib) = self.library.clone() {
            if !opened.is_empty() {
                tasks.push(Task::perform(
                    jobs::blocking(move || {
                        for p in opened {
                            let _ = lib.record_recent(&p);
                        }
                    }),
                    |_| Message::RefreshRecents,
                ));
            }
        }
        Task::batch(tasks)
    }

    pub fn refresh_recents(&self) -> Task<Message> {
        match self.library.clone() {
            Some(lib) => Task::perform(jobs::load_recents(lib, 50), Message::RecentsLoaded),
            None => Task::none(),
        }
    }

    // ---- Fenêtre ---------------------------------------------------------------

    pub fn set_fullscreen(&mut self, on: bool) -> Task<Message> {
        let Some(id) = self.main else { return Task::none() };
        if self.fullscreen == on {
            return Task::none();
        }
        self.fullscreen = on;
        self.sync_caption();
        window::change_mode(id, if on { window::Mode::Fullscreen } else { window::Mode::Windowed })
    }

    /// Transmet la géométrie de la barre de titre au test de survol natif.
    pub fn sync_caption(&self) {
        let mut layout = platform::CaptionLayout::default();
        if self.fullscreen {
            layout.height = 0.0;
        } else {
            let (x, w) = chrome::tabs_region(self);
            layout.no_drag[0] = (x, w);
        }
        platform::set_caption_layout(layout);
    }

    fn on_window_event(&mut self, id: window::Id, event: window::Event) -> Task<Message> {
        if Some(id) == self.pip {
            return match event {
                window::Event::CloseRequested | window::Event::Closed => video::update(self, video::Msg::PipClosed(id)),
                window::Event::FileDropped(p) => self.open_paths(vec![p]),
                _ => Task::none(),
            };
        }
        if Some(id) != self.main {
            return Task::none();
        }
        match event {
            window::Event::Moved(_) => {
                glass::refresh_geometry(self);
                Task::none()
            }
            window::Event::Resized(size) => {
                if !self.fullscreen {
                    self.window_size = size;
                }
                self.sync_caption();
                glass::refresh_geometry(self);
                Task::batch([
                    window::get_maximized(id).map(Message::Maximized),
                    window::get_scale_factor(id).map(Message::ScaleFactor),
                ])
            }
            window::Event::CloseRequested => self.update(Message::CloseMain),
            window::Event::FileDropped(p) => self.open_paths(vec![p]),

            window::Event::Closed => {
                self.main = None;
                self.main_raw = None;
                Task::none()
            }
            _ => Task::none(),
        }
    }

    // ---- Mise à jour -----------------------------------------------------------

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Noop => Task::none(),

            Message::MainOpened(id) => window::get_raw_id::<Message>(id).map(Message::MainRaw),
            Message::MainRaw(raw) => {
                let Some(id) = self.main else { return Task::none() };
                self.main_raw = Some(raw);
                platform::init_main_window(raw);
                self.sync_caption();
                let glass_task =
                    if self.settings.backdrop.is_glass() { settings_screen::apply_backdrop(self) } else { Task::none() };
                if self.settings.smtc && self.media_controls.is_none() {
                    self.media_controls = SystemMedia::new(Some(raw));
                }
                let mut tasks = vec![window::change_mode(id, window::Mode::Windowed), glass_task];
                if self.maximized {
                    tasks.push(window::maximize(id, true));
                }
                tasks.push(window::gain_focus(id));
                tasks.push(window::get_scale_factor(id).map(Message::ScaleFactor));
                let pending = std::mem::take(&mut self.pending_open);
                if !pending.is_empty() {
                    tasks.push(self.open_paths(pending));
                }
                log::info!("fenêtre prête en {:?}", self.started.elapsed());
                Task::batch(tasks)
            }
            Message::Window(id, event) => self.on_window_event(id, event),
            Message::Key(key, modifiers) => {
                self.modifiers = modifiers;
                match shortcuts::handle(self, key, modifiers) {
                    Some(msg) => self.update(msg),
                    None => Task::none(),
                }
            }
            Message::Maximized(m) => {
                self.maximized = m;
                Task::none()
            }
            Message::ScaleFactor(sf) => {
                self.scale_factor = sf;
                Task::none()
            }
            Message::Minimize => self.main.map(|id| window::minimize(id, true)).unwrap_or_else(Task::none),
            Message::MaxButtonHover(h) => {
                self.max_hover = h;
                Task::none()
            }
            Message::CloseMain => match self.main {
                Some(id) => window::get_maximized(id).map(Message::CloseConfirmed),
                None => Task::none(),
            },
            Message::CloseConfirmed(maximized) => {
                self.settings.window_maximized = maximized;
                if !maximized && !self.fullscreen {
                    self.settings.window_width = self.window_size.width;
                    self.settings.window_height = self.window_size.height;
                }
                self.settings.last_session = self.session_paths();
                let video_task = video::update(self, video::Msg::Shutdown);
                self.save_settings();
                let mut tasks = vec![video_task];
                if let Some(pip) = self.pip.take() {
                    tasks.push(window::close(pip));
                }
                if let Some(id) = self.main.take() {
                    tasks.push(window::close(id));
                }
                self.main_raw = None;
                if self.settings.start_with_windows && self.resident {
                    // Résident : prêt à rouvrir instantanément.
                    self.tabs = Tabs::new(Nav::Home);
                    Task::batch(tasks)
                } else {
                    tasks.push(iced::exit());
                    Task::batch(tasks)
                }
            }
            Message::ToggleFullscreen => {
                let on = !self.fullscreen;
                self.set_fullscreen(on)
            }
            Message::ExitFullscreen => self.set_fullscreen(false),

            Message::Ipc(paths) => {
                if paths.is_empty() {
                    match self.main {
                        Some(id) => Task::batch([window::minimize(id, false), window::gain_focus(id)]),
                        None => self.open_main_window(),
                    }
                } else {
                    let focus = self.main.map(|id| Task::batch([window::minimize(id, false), window::gain_focus(id)]));
                    let open = self.open_paths(paths);
                    Task::batch([open, focus.unwrap_or_else(Task::none)])
                }
            }
            Message::MediaKey(key) => video::media_key(self, key),
            Message::LibraryReady(lib) => {
                self.library = lib;
                let mut tasks = vec![self.refresh_recents(), library::reload(self)];
                if self.settings.start_screen == StartScreen::DerniereSession && !self.settings.last_session.is_empty() {
                    let session: Vec<PathBuf> = self.settings.last_session.iter().filter(|p| p.exists()).cloned().collect();
                    if !session.is_empty() && self.pending_open.is_empty() {
                        tasks.push(self.open_paths(session));
                    }
                }
                if let Some(folder) = self.pending_library.take() {
                    self.tabs.navigate(Nav::Library);
                    tasks.push(self.update(Message::FolderPicked(Some(folder))));
                }
                Task::batch(tasks)
            }
            Message::CacheReady(cache) => {
                self.thumbs.set_cache(cache);
                Task::none()
            }
            Message::Heartbeat(now) => {
                self.thumbs.check_stuck(now);
                settings_screen::watch_theme(self);
                video::update(self, video::Msg::Heartbeat)
            }
            Message::Frame(now) => {
                let mut tasks = Vec::new();
                for v in self.tabs.viewers_mut() {
                    v.on_frame(now);
                }
                tasks.push(video::update(self, video::Msg::Frame));
                Task::batch(tasks)
            }

            Message::Navigate(nav) => {
                self.tabs.navigate(nav);
                self.sync_caption();
                screens::on_navigate(self, nav)
            }
            Message::SelectTab(i) => {
                self.tabs.select(i);
                self.sync_caption();
                screens::on_tab_selected(self)
            }
            Message::CloseTab(i) => {
                let closed = self.tabs.close(i);
                self.sync_caption();
                let mut tasks = vec![screens::on_tab_selected(self)];
                if let Some(Page::Player) = closed {
                    tasks.push(video::update(self, video::Msg::Stop));
                }
                Task::batch(tasks)
            }
            Message::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                Task::none()
            }
            Message::ToggleSection(i) => {
                if let Some(c) = self.sections_collapsed.get_mut(i) {
                    *c = !*c;
                }
                Task::none()
            }

            Message::OpenDialog(kind) => Task::perform(jobs::pick_files(kind), Message::Open),
            Message::Open(paths) => {
                if paths.is_empty() {
                    Task::none()
                } else {
                    self.open_paths(paths)
                }
            }
            Message::AddFolder => Task::perform(jobs::pick_folder(), Message::FolderPicked),
            Message::FolderPicked(None) => Task::none(),
            Message::FolderPicked(Some(folder)) => {
                if !self.settings.library_folders.contains(&folder) {
                    self.settings.library_folders.push(folder.clone());
                    self.save_settings();
                }
                let Some(lib) = self.library.clone() else {
                    return self.toast("Bibliothèque indisponible.");
                };
                self.library_view.scanning = true;
                let t = self.toast(format!("Analyse de « {} »…", folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
                Task::batch([t, Task::perform(jobs::scan_folders(lib, vec![folder]), Message::Scanned)])
            }
            Message::Scanned(result) => {
                self.library_view.scanning = false;
                let t = match result {
                    Ok(n) => self.toast(format!("{n} médias dans la bibliothèque.")),
                    Err(e) => self.toast(format!("Analyse impossible : {e}")),
                };
                Task::batch([t, library::reload(self)])
            }
            Message::RecentsLoaded((recents, progress)) => {
                self.recents = recents;
                self.progress = progress;
                let paths: Vec<PathBuf> = self.recents.iter().map(|r| r.item.path.clone()).collect();
                self.thumbs.request(paths, crate::thumbs::SMALL)
            }
            Message::RefreshRecents => self.refresh_recents(),

            Message::ThumbReady(path, size, thumb) => {
                self.thumbs.on_ready(path, size, thumb);
                Task::none()
            }
            Message::VideoThumbCached(path, size, thumb) => {
                self.thumbs.on_video_cached(path, size, thumb);
                Task::none()
            }
            Message::VideoThumbRendered(result) => self.thumbs.on_video_rendered(&result),
            Message::MediaInfo(path, w, h, d) => {
                let Some(lib) = self.library.clone() else { return Task::none() };
                Task::perform(
                    jobs::blocking(move || {
                        let _ = lib.set_media_info(&path, w, h, d);
                    }),
                    |_| Message::Noop,
                )
            }

            Message::Home(msg) => home::update(self, msg),
            Message::Library(msg) => library::update(self, msg),
            Message::Settings(msg) => settings_screen::update(self, msg),
            Message::Photo(tab, msg) => photo::update(self, tab, msg),
            Message::Video(msg) => video::update(self, msg),
            Message::Glass(msg) => glass::update(self, msg),

            Message::ToastExpired(id) => {
                self.toasts.retain(|t| t.id != id);
                Task::none()
            }
            Message::Reveal(path) => {
                platform::reveal_in_file_manager(&path);
                Task::none()
            }
        }
    }

    /// Médias ouverts (pour « Dernière session »).
    fn session_paths(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for t in &self.tabs.list {
            match &t.page {
                Page::Viewer(v) => out.extend(v.current_path().map(|p| p.to_path_buf())),
                Page::Player => out.extend(self.video.current_path()),
                Page::Nav(_) => {}
            }
        }
        out
    }

    // ---- Affichage -------------------------------------------------------------

    fn view(&self, id: window::Id) -> Element<'_, Message> {
        if Some(id) == self.pip {
            return crate::screens::pip::view(self);
        }
        let content = screens::view(self);
        let body: Element<'_, Message> = if self.fullscreen {
            content
        } else {
            column![
                chrome::titlebar(self),
                row![chrome::sidebar(self), container(content).width(Length::Fill).height(Length::Fill)]
                    .height(Length::Fill)
            ]
            .into()
        };
        let layered = stack![glass::background(self, body), chrome::toasts(self)];
        container(layered).style(style::window).width(Length::Fill).height(Length::Fill).into()
    }

    // ---- Souscriptions ---------------------------------------------------------

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            bus::subscription(),
            event::listen_with(on_event),
            time::every(Duration::from_secs(1)).map(Message::Heartbeat),
        ];
        let animating = self.tabs.list.iter().any(|t| matches!(&t.page, Page::Viewer(v) if v.needs_frames()))
            || self.video.needs_frames();
        if animating {
            subs.push(window::frames().map(Message::Frame));
        }
        subs.extend(photo::subscriptions(self));
        subs.push(video::subscription(self));
        Subscription::batch(subs)
    }
}

fn on_event(event: iced::Event, status: event::Status, id: window::Id) -> Option<Message> {
    match event {
        iced::Event::Window(e) => match e {
            window::Event::Resized(_)
            | window::Event::Moved(_)
            | window::Event::CloseRequested
            | window::Event::Closed
            | window::Event::FileDropped(_) => Some(Message::Window(id, e)),
            _ => None,
        },
        iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            // Une saisie en cours (recherche) garde ses touches.
            (status == event::Status::Ignored).then_some(Message::Key(key, modifiers))
        }
        _ => None,
    }
}
