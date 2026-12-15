//! Raccourcis clavier. Les touches dépendent de l'onglet actif : lecteur
//! vidéo (Espace, J/K/L, flèches, F, M…), visionneuse photo, ou global.

use crate::app::{App, Message};
use crate::screens::{photo, video};
use crate::tabs::{Nav, Page};
use iced::keyboard::{key::Named, Key, Modifiers};

/// Aide affichée dans Paramètres › Raccourcis.
pub const HELP: &[(&str, &[(&str, &str)])] = &[
    (
        "Général",
        &[
            ("Ctrl+O", "Ouvrir des fichiers"),
            ("Ctrl+W", "Fermer l'onglet"),
            ("Ctrl+Tab / Ctrl+Maj+Tab", "Onglet suivant / précédent"),
            ("Ctrl+B", "Afficher ou masquer la barre latérale"),
            ("F11 / F", "Plein écran"),
            ("Échap", "Quitter le plein écran"),
            ("Ctrl+,", "Paramètres"),
        ],
    ),
    (
        "Vidéo",
        &[
            ("Espace / K", "Lecture / pause"),
            ("J / L", "Reculer / avancer de 10 s"),
            ("← / →", "Reculer / avancer de 5 s"),
            ("Maj+← / Maj+→", "Reculer / avancer de 1 min"),
            ("↑ / ↓", "Volume"),
            ("M", "Couper le son"),
            (", / .", "Image précédente / suivante"),
            ("[ / ]", "Vitesse − / +"),
            ("Retour arrière", "Vitesse normale"),
            ("B", "Boucle A-B"),
            ("C", "Sous-titres suivants"),
            ("A", "Piste audio suivante"),
            ("S", "Capture d'écran"),
            ("P", "Picture-in-Picture"),
            ("N / Maj+N", "Média suivant / précédent"),
            ("0 … 9", "Aller à 0 %, 10 % … 90 %"),
            ("I", "Informations"),
        ],
    ),
    (
        "Photos",
        &[
            ("← / →", "Photo précédente / suivante"),
            ("Début / Fin", "Première / dernière photo"),
            ("+ / −", "Zoom avant / arrière"),
            ("0 / 1", "Ajuster / taille réelle (100 %)"),
            ("R / Maj+R", "Rotation horaire / antihoraire"),
            ("H / V", "Miroir horizontal / vertical"),
            ("Espace", "Diaporama"),
            ("E", "Retouche (recadrage, lumière, couleurs)"),
            ("C", "Comparer côte à côte"),
            ("I", "Informations"),
            ("Ctrl+C", "Copier l'image"),
            ("Suppr", "Mettre à la corbeille"),
        ],
    ),
];

pub fn handle(app: &App, key: Key, m: Modifiers) -> Option<Message> {
    let ctrl = m.control() || m.command();
    let shift = m.shift();

    // ---- Global
    match key.as_ref() {
        Key::Character("o") if ctrl => return Some(Message::OpenDialog(None)),
        Key::Character("w") if ctrl => return Some(Message::CloseTab(app.tabs.active)),
        Key::Character("b") if ctrl => return Some(Message::ToggleSidebar),
        Key::Character(",") if ctrl => return Some(Message::Navigate(Nav::Settings)),
        Key::Named(Named::Tab) if ctrl => {
            let n = app.tabs.list.len();
            let i = if shift { (app.tabs.active + n - 1) % n } else { (app.tabs.active + 1) % n };
            return Some(Message::SelectTab(i));
        }
        Key::Named(Named::F11) => return Some(Message::ToggleFullscreen),
        _ => {}
    }

    match &app.tabs.active().page {
        Page::Player => video_key(app, key, m),
        Page::Viewer(_) => photo_key(app, key, m),
        Page::Nav(_) => match key.as_ref() {
            Key::Named(Named::Escape) if app.fullscreen => Some(Message::ExitFullscreen),
            _ => None,
        },
    }
}

fn video_key(app: &App, key: Key, m: Modifiers) -> Option<Message> {
    use video::Msg as V;
    let shift = m.shift();
    let ctrl = m.control();
    let msg = match key.as_ref() {
        Key::Named(Named::Space) | Key::Character("k") => V::TogglePause,
        Key::Character("j") => V::SeekRelative(-10.0),
        Key::Character("l") => V::SeekRelative(10.0),
        Key::Named(Named::ArrowLeft) => V::SeekRelative(if shift { -60.0 } else { -5.0 }),
        Key::Named(Named::ArrowRight) => V::SeekRelative(if shift { 60.0 } else { 5.0 }),
        Key::Named(Named::ArrowUp) => V::VolumeDelta(5.0),
        Key::Named(Named::ArrowDown) => V::VolumeDelta(-5.0),
        Key::Character("m") => V::ToggleMute,
        Key::Character(",") => V::FrameBack,
        Key::Character(".") => V::FrameStep,
        Key::Character("[") => V::SpeedStep(-1),
        Key::Character("]") => V::SpeedStep(1),
        Key::Named(Named::Backspace) => V::Speed(1.0),
        Key::Character("b") => V::CycleAbLoop,
        Key::Character("c") => V::CycleSubtitles,
        Key::Character("a") => V::CycleAudio,
        Key::Character("s") if !ctrl => V::Screenshot,
        Key::Character("p") => V::TogglePip,
        Key::Character("n") if shift => V::Previous,
        Key::Character("n") => V::Next,
        Key::Character("i") => V::ToggleInfo,
        Key::Character("f") => return Some(Message::ToggleFullscreen),
        Key::Named(Named::Escape) => {
            if app.fullscreen {
                return Some(Message::ExitFullscreen);
            }
            V::ClosePanels
        }
        Key::Named(Named::Home) => V::SeekFraction(0.0),
        Key::Character(c) if c.len() == 1 && c.as_bytes()[0].is_ascii_digit() => {
            V::SeekFraction((c.as_bytes()[0] - b'0') as f32 / 10.0)
        }
        _ => return None,
    };
    Some(Message::Video(msg))
}

fn photo_key(app: &App, key: Key, m: Modifiers) -> Option<Message> {
    use photo::Msg as P;
    let tab = app.tabs.active().id;
    let shift = m.shift();
    let ctrl = m.control();
    let editing = app.tabs.active_viewer().is_some_and(|v| v.is_editing());
    let msg = match key.as_ref() {
        Key::Named(Named::ArrowLeft) if !editing => P::Prev,
        Key::Named(Named::ArrowRight) if !editing => P::Next,
        Key::Named(Named::Home) => P::First,
        Key::Named(Named::End) => P::Last,
        Key::Character("+") | Key::Character("=") => P::ZoomIn,
        Key::Character("-") => P::ZoomOut,
        Key::Character("0") => P::ZoomFit,
        Key::Character("1") => P::ZoomActual,
        Key::Character("r") if shift => P::RotateCcw,
        Key::Character("r") => P::RotateCw,
        Key::Character("h") => P::FlipH,
        Key::Character("v") if !ctrl => P::FlipV,
        Key::Named(Named::Space) => P::ToggleSlideshow,
        Key::Character("e") => P::ToggleEdit,
        Key::Character("c") if ctrl => P::Copy,
        Key::Character("c") => P::ToggleCompare,
        Key::Character("s") if ctrl && editing => P::Export,
        Key::Character("i") => P::ToggleInfo,
        Key::Named(Named::Delete) => P::Delete,
        Key::Character("f") => return Some(Message::ToggleFullscreen),
        Key::Named(Named::Escape) => {
            if app.fullscreen {
                return Some(Message::ExitFullscreen);
            }
            P::Escape
        }
        _ => return None,
    };
    Some(Message::Photo(tab, msg))
}
