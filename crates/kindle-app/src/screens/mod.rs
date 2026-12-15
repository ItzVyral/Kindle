//! Écrans de l'application. Chaque module expose son état, ses messages,
//! `update` et `view` ; l'état partagé (bibliothèque, vignettes, réglages)
//! vit dans [`App`].

pub mod home;
pub mod library;
pub mod photo;
pub mod pip;
pub mod settings;
pub mod video;

use crate::app::{App, Message};
use crate::tabs::{Nav, Page};
use crate::ui::El;
use iced::widget::container;
use iced::{Length, Padding, Task};

/// Marge des pages (x = 224 sur la maquette : barre latérale 196 + 28).
pub const PAGE_PADDING: f32 = 28.0;

pub fn page_padding() -> Padding {
    Padding { top: 24.0, right: PAGE_PADDING, bottom: 0.0, left: PAGE_PADDING }
}

pub fn view(app: &App) -> El<'_> {
    let tab = app.tabs.active();
    let content: El = match &tab.page {
        Page::Nav(Nav::Home) => home::view(app),
        Page::Nav(Nav::Settings) => settings::view(app),
        Page::Nav(nav @ (Nav::Photos | Nav::Videos | Nav::Library | Nav::Favorites)) => library::view(app, *nav),
        Page::Nav(Nav::Folders) => library::folders_view(app),
        Page::Nav(Nav::Recents) => home::recents_view(app),
        Page::Viewer(v) => photo::view(app, v),
        Page::Player => video::view(app),
    };
    container(content).width(Length::Fill).height(Length::Fill).into()
}

/// Préparation d'une page de navigation (requêtes, vignettes).
pub fn on_navigate(app: &mut App, nav: Nav) -> Task<Message> {
    match nav {
        Nav::Photos | Nav::Videos | Nav::Library | Nav::Favorites => library::enter(app, nav),
        Nav::Home | Nav::Recents => app.refresh_recents(),
        Nav::Folders => library::enter_folders(app),
        Nav::Settings => settings::enter(app),
    }
}

pub fn on_tab_selected(app: &mut App) -> Task<Message> {
    match &app.tabs.active().page {
        Page::Nav(nav) => {
            let nav = *nav;
            on_navigate(app, nav)
        }
        Page::Viewer(_) | Page::Player => Task::none(),
    }
}
