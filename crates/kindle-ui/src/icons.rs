//! Icônes : SVG extraits des maquettes (`assets/icons`), complétés par
//! Lucide (`assets/icons/lucide`) pour les actions absentes des maquettes.
//! Rendu par resvg (via le widget SVG d'iced) et teinté à la volée :
//! gris secondaire au repos, corail quand l'élément est actif.

use iced::widget::svg::{self, Svg};
use iced::{Color, Length};
use std::sync::OnceLock;

macro_rules! icons {
    ($($variant:ident => $file:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Icon { $($variant,)* }

        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$variant,)*];

            fn bytes(self) -> &'static [u8] {
                match self {
                    $(Icon::$variant => include_bytes!(concat!("../../../assets/icons/", $file)),)*
                }
            }
        }
    };
}

icons! {
    // Extraites des maquettes
    WinMinimize => "win-minimize.svg",
    WinMaximize => "win-maximize.svg",
    WinClose => "win-close.svg",
    TabClose => "tab-close.svg",
    Sidebar => "sidebar.svg",
    Home => "home.svg",
    Image => "image.svg",
    Film => "film.svg",
    Grid => "grid.svg",
    Settings => "settings.svg",
    Folder => "folder.svg",
    Clock => "clock.svg",
    ArrowRight => "arrow-right.svg",
    ChevronRight => "chevron-right.svg",
    Play => "play.svg",
    CardFilm => "card-film.svg",
    CardImage => "card-image.svg",
    CardGrid => "card-grid.svg",
    Plus => "plus.svg",
    ChevronDown => "chevron-down.svg",
    Rotate => "rotate.svg",
    Info => "info.svg",
    Close => "close.svg",
    ChevronLeftLg => "chevron-left-lg.svg",
    ChevronRightLg => "chevron-right-lg.svg",
    Volume => "volume.svg",
    Gear => "gear.svg",
    Pip => "pip.svg",
    Fullscreen => "fullscreen.svg",
    SkipBack => "skip-back.svg",
    Pause => "pause.svg",
    SkipForward => "skip-forward.svg",
    Sort => "sort.svg",
    GridSmall => "grid-small.svg",
    Search => "search.svg",
    PlaySmall => "play-small.svg",
    // Lucide
    Trash => "lucide/trash.svg",
    Copy => "lucide/copy.svg",
    Star => "lucide/star.svg",
    Flip => "lucide/flip.svg",
    Crop => "lucide/crop.svg",
    Sliders => "lucide/sliders.svg",
    Download => "lucide/download.svg",
    Camera => "lucide/camera.svg",
    Repeat => "lucide/repeat.svg",
    Captions => "lucide/captions.svg",
    VolumeX => "lucide/volume-x.svg",
    Tag => "lucide/tag.svg",
    Monitor => "lucide/monitor.svg",
    Minimize => "lucide/minimize.svg",
    ZoomIn => "lucide/zoom-in.svg",
    ZoomOut => "lucide/zoom-out.svg",
    Columns => "lucide/columns.svg",
    ListVideo => "lucide/list-video.svg",
    Gauge => "lucide/gauge.svg",
    FolderOpen => "lucide/folder-open.svg",
    Check => "lucide/check.svg",
    Save => "lucide/save.svg",
    AudioLines => "lucide/audio-lines.svg",
    Sun => "lucide/sun.svg",
    Undo => "lucide/undo.svg",
    List => "lucide/list.svg",
    Bookmark => "lucide/bookmark.svg",
    ArrowLeft => "lucide/arrow-left.svg",
    Scan => "lucide/scan.svg",
    StepBack => "lucide/step-back.svg",
    StepForward => "lucide/step-forward.svg",
    WinRestore => "lucide/restore.svg",
}

impl Icon {
    /// Poignée SVG mise en cache (le hachage du contenu n'est fait qu'une fois).
    pub fn handle(self) -> svg::Handle {
        static HANDLES: OnceLock<Vec<svg::Handle>> = OnceLock::new();
        let handles = HANDLES.get_or_init(|| Icon::ALL.iter().map(|i| svg::Handle::from_memory(i.bytes())).collect());
        let index = Icon::ALL.iter().position(|i| *i == self).expect("icône déclarée");
        handles[index].clone()
    }
}

/// Icône de `size` px teintée en `color`.
pub fn icon<'a>(icon: Icon, size: f32, color: Color) -> Svg<'a> {
    Svg::new(icon.handle())
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_theme, _status| svg::Style { color: Some(color) })
}

/// Logo de la barre de titre (dégradé corail d'origine, non teinté).
pub fn logo<'a>(size: f32) -> Svg<'a> {
    static LOGO: OnceLock<svg::Handle> = OnceLock::new();
    let h = LOGO.get_or_init(|| svg::Handle::from_memory(&include_bytes!("../../../assets/logo/kindle-mark.svg")[..]));
    Svg::new(h.clone()).width(Length::Fixed(size)).height(Length::Fixed(size))
}

/// Icône de l'application en pleine taille (écran « À propos »).
pub fn app_icon<'a>(size: f32) -> Svg<'a> {
    static APP: OnceLock<svg::Handle> = OnceLock::new();
    let h = APP.get_or_init(|| svg::Handle::from_memory(&include_bytes!("../../../assets/logo/kindle-app.svg")[..]));
    Svg::new(h.clone()).width(Length::Fixed(size)).height(Length::Fixed(size))
}
