//! Habillage de la fenêtre : barre de titre intégrée (logo, onglets, boutons
//! Windows 11) et barre latérale repliable — mesures relevées sur les
//! maquettes 1280 × 800.

use crate::app::{App, Message};
use crate::tabs::{Nav, Page};
use crate::ui::{self, El};
use iced::widget::{button, column, container, horizontal_space, mouse_area, row, stack, text, Space};
use iced::{Alignment, Length, Padding};
use kindle_ui::icons::{icon, Icon};
use kindle_ui::style;
use kindle_ui::theme::{self, palette, size};

/// Largeur de la zone logo (= barre latérale) avant les onglets.
const BRAND_WIDTH: f32 = 196.0;
/// Écart entre la zone logo et le premier onglet (x = 214 sur la maquette).
const TABS_GAP: f32 = 18.0;
const TAB_WIDTH: f32 = 226.0;
const TAB_SPACING: f32 = 6.0;
const BUTTON_WIDTH: f32 = 42.0;
const BUTTONS_MARGIN: f32 = 12.0;

fn tab_width(app: &App) -> f32 {
    let n = app.tabs.list.len().max(1) as f32;
    let available = app.window_size.width - BRAND_WIDTH - TABS_GAP - 3.0 * BUTTON_WIDTH - BUTTONS_MARGIN - 48.0;
    ((available - TAB_SPACING * (n - 1.0)) / n).clamp(120.0, TAB_WIDTH)
}

/// Zone des onglets (x, largeur) : ni déplacement de fenêtre ni double-clic.
pub fn tabs_region(app: &App) -> (f32, f32) {
    let n = app.tabs.list.len() as f32;
    (BRAND_WIDTH + TABS_GAP, n * tab_width(app) + (n - 1.0).max(0.0) * TAB_SPACING)
}

pub fn tab_title(app: &App, page: &Page) -> String {
    match page {
        Page::Nav(n) => n.title().to_string(),
        Page::Viewer(v) => v.file_name(),
        Page::Player => app.video.tab_title(),
    }
}

// ---- Barre de titre ----------------------------------------------------------------

pub fn titlebar(app: &App) -> El<'_> {
    let p = palette();
    let brand = container(
        row![kindle_ui::icons::logo(18.0), text("Kindle").size(17).font(theme::semibold()).color(p.text)]
            .spacing(9)
            .align_y(Alignment::Center),
    )
    .padding(Padding { left: 19.0, ..Padding::ZERO })
    .width(BRAND_WIDTH + TABS_GAP)
    .height(Length::Fill)
    .center_y(Length::Fill);

    let w = tab_width(app);
    let mut tabs = row![].spacing(TAB_SPACING).align_y(Alignment::Center);
    for (i, tab) in app.tabs.list.iter().enumerate() {
        let active = i == app.tabs.active;
        let title = tab_title(app, &tab.page);
        let label = container(
            text(title)
                .size(size::compact())
                .font(theme::semibold())
                .color(if active { p.text } else { p.muted })
                .wrapping(text::Wrapping::None),
        )
        .clip(true)
        .width(Length::Fill);
        let close = button(container(icon(Icon::TabClose, 12.0, p.muted)).center(Length::Fill))
            .width(20)
            .height(20)
            .padding(0)
            .style(style::ghost)
            .on_press(Message::CloseTab(i));
        let content = row![label, close].spacing(6).align_y(Alignment::Center);
        let b = button(container(content).center_y(Length::Fill))
            .width(w)
            .height(32)
            .padding(Padding { top: 0.0, right: 6.0, bottom: 0.0, left: 12.0 })
            .style(style::tab(active))
            .on_press(Message::SelectTab(i));
        // Clic du milieu : ferme l'onglet, comme dans un navigateur.
        tabs = tabs.push(mouse_area(b).on_middle_press(Message::CloseTab(i)));
    }

    let maximized = app.maximized;
    let max_icon = if maximized { Icon::WinRestore } else { Icon::WinMaximize };
    let controls = row![
        window_button(Icon::WinMinimize, false, false, Some(Message::Minimize)),
        // Agrandir : le clic est traité nativement (HTMAXBUTTON) pour que
        // Windows 11 affiche les dispositions d'ancrage au survol.
        window_button(max_icon, false, app.max_hover, None),
        window_button(Icon::WinClose, true, false, Some(Message::CloseMain)),
    ]
    .align_y(Alignment::Center);

    let bar = row![brand, tabs, horizontal_space(), controls, Space::with_width(BUTTONS_MARGIN)]
        .align_y(Alignment::Center)
        .height(Length::Fill);
    column![
        container(bar).style(style::titlebar).height(47).width(Length::Fill),
        container(Space::new(Length::Fill, 1)).style(style::divider).height(1).width(Length::Fill),
    ]
    .into()
}

fn window_button<'a>(ic: Icon, close: bool, forced_hover: bool, msg: Option<Message>) -> El<'a> {
    let p = palette();
    let color = if forced_hover { p.text } else { p.muted };
    let b = button(container(icon(ic, 14.0, color)).center(Length::Fill))
        .width(BUTTON_WIDTH)
        .height(32)
        .padding(0)
        .style(move |t, status| {
            let status = if forced_hover { button::Status::Hovered } else { status };
            // Sans message, iced considère le bouton désactivé : on garde
            // l'apparence normale (le clic est géré par Windows).
            let status = if matches!(status, button::Status::Disabled) { button::Status::Active } else { status };
            style::window_control(close)(t, status)
        });
    match msg {
        Some(m) => b.on_press(m).into(),
        None => b.into(),
    }
}

// ---- Barre latérale ---------------------------------------------------------------------

pub const SIDEBAR_WIDTH: f32 = 196.0;
pub const SIDEBAR_COLLAPSED: f32 = 64.0;

pub fn sidebar(app: &App) -> El<'_> {
    let p = palette();
    let open = app.sidebar_open;
    let current = app.tabs.active().highlighted();
    let width = if open { SIDEBAR_WIDTH - 1.0 } else { SIDEBAR_COLLAPSED - 1.0 };

    let mut col = column![].width(Length::Fill);

    // En-tête « ESPACE DE TRAVAIL » + bouton de repli.
    let toggle = ui::icon_button_colored(
        Icon::Sidebar,
        if open { "Réduire la barre latérale" } else { "Déplier la barre latérale" },
        Some(Message::ToggleSidebar),
        p.muted,
        16.0,
    );
    if open {
        col = col.push(
            row![section_header("Espace de travail", 0, app), horizontal_space(), toggle]
                .align_y(Alignment::Center)
                .padding(Padding { top: 11.0, right: 18.0, bottom: 0.0, left: 6.0 }),
        );
    } else {
        col = col.push(container(toggle).center_x(Length::Fill).padding(Padding { top: 11.0, ..Padding::ZERO }));
    }
    col = col.push(ui::vspace(if open { 13.0 } else { 9.0 }));

    if open || !app.sections_collapsed[0] {
        let items = [
            (Nav::Home, Icon::Home),
            (Nav::Photos, Icon::Image),
            (Nav::Videos, Icon::Film),
            (Nav::Library, Icon::Grid),
        ];
        if !app.sections_collapsed[0] || !open {
            let mut list = column![].spacing(6);
            for (nav, ic) in items {
                list = list.push(nav_item(nav, ic, current == nav, open));
            }
            col = col.push(container(list).padding([0, 10]));
        }
    }

    col = col.push(ui::vspace(18.0));
    col = col.push(container(ui::divider()).padding([0, if open { 16 } else { 12 }]));
    col = col.push(ui::vspace(if open { 16.0 } else { 12.0 }));

    if open {
        col = col.push(container(section_header("Raccourcis", 1, app)).padding(Padding { left: 6.0, ..Padding::ZERO }));
        col = col.push(ui::vspace(10.0));
    }
    if !app.sections_collapsed[1] || !open {
        let shortcuts = [
            (Nav::Folders, Icon::Folder),
            (Nav::Recents, Icon::Clock),
            (Nav::Favorites, Icon::Star),
        ];
        let mut list = column![];
        for (nav, ic) in shortcuts {
            list = list.push(shortcut_item(nav, ic, current == nav, open));
        }
        col = col.push(container(list).padding([0, 10]));
    }

    col = col.push(Space::with_height(Length::Fill));
    col = col.push(container(ui::divider()).padding([0, if open { 16 } else { 12 }]));
    col = col.push(ui::vspace(12.0));
    col = col.push(container(nav_item(Nav::Settings, Icon::Settings, current == Nav::Settings, open)).padding([0, 10]));
    col = col.push(ui::vspace(if open { 14.0 } else { 10.0 }));

    // Pied : « Mode local » (aucun compte, aucun nuage).
    let dot = container(Space::new(6, 6)).style(style::dot(p.success)).width(6).height(6);
    let footer: El = if open {
        row![dot, ui::caption("Mode local")].spacing(8).align_y(Alignment::Center).into()
    } else {
        ui::with_tooltip(container(dot).center_x(Length::Fill), "Mode local : vos fichiers restent sur ce PC")
    };
    col = col.push(container(footer).padding(Padding { left: if open { 19.0 } else { 0.0 }, bottom: 18.0, ..Padding::ZERO }));

    row![
        container(col).style(style::sidebar).width(width).height(Length::Fill),
        container(Space::new(1, Length::Fill)).style(style::divider).width(1).height(Length::Fill),
    ]
    .into()
}

fn section_header<'a>(label: &'a str, index: usize, app: &App) -> El<'a> {
    let collapsed = app.sections_collapsed[index];
    let p = palette();
    // Chevron seulement quand la section est repliée (la maquette n'en montre pas).
    let mut content = row![ui::overline(label)].spacing(6).align_y(Alignment::Center);
    if collapsed {
        content = content.push(icon(Icon::ChevronRight, 10.0, kindle_ui::style::alpha(p.muted, 0.7)));
    }
    button(content)
        .padding([4, 10])
        .style(|_, _| button::Style { background: None, ..Default::default() })
        .on_press(Message::ToggleSection(index))
        .into()
}

/// Item principal : 175 × 38, rayon 10, fond carte si actif + barre corail.
fn nav_item<'a>(nav: Nav, ic: Icon, active: bool, open: bool) -> El<'a> {
    let p = palette();
    let color = if active { p.accent } else { p.muted };
    let label_color = if active { p.text } else { p.muted };
    let content: El = if open {
        row![
            icon(ic, 18.0, color),
            text(nav.title()).size(size::body()).font(if active { theme::semibold() } else { theme::body() }).color(label_color)
        ]
        .spacing(14)
        .align_y(Alignment::Center)
        .into()
    } else {
        container(icon(ic, 18.0, color)).center_x(Length::Fill).into()
    };
    let b = button(container(content).center_y(Length::Fill))
        .width(Length::Fill)
        .height(38)
        .padding(Padding { left: if open { 12.0 } else { 0.0 }, ..Padding::ZERO })
        .style(style::nav_item(active))
        .on_press(Message::Navigate(nav));
    let item: El = if active {
        let bar = container(Space::new(3, 22)).style(style::active_indicator).width(3).height(22);
        stack![b, container(bar).center_y(Length::Fill).height(38)].into()
    } else {
        b.into()
    };
    if open {
        item
    } else {
        ui::with_tooltip(item, nav.title())
    }
}

/// Raccourci : icône 16, libellé discret, sans fond sauf au survol.
fn shortcut_item<'a>(nav: Nav, ic: Icon, active: bool, open: bool) -> El<'a> {
    let p = palette();
    let color = if active { p.accent } else { p.muted };
    let content: El = if open {
        row![
            icon(ic, 16.0, color),
            text(nav.title()).size(size::body()).font(if active { theme::semibold() } else { theme::body() }).color(if active { p.text } else { p.muted })
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into()
    } else {
        container(icon(ic, 16.0, color)).center_x(Length::Fill).into()
    };
    let b = button(container(content).center_y(Length::Fill))
        .width(Length::Fill)
        .height(38)
        .padding(Padding { left: if open { 12.0 } else { 0.0 }, ..Padding::ZERO })
        .style(style::nav_item(active))
        .on_press(Message::Navigate(nav));
    if open {
        b.into()
    } else {
        ui::with_tooltip(b, nav.title())
    }
}

// ---- Notifications ---------------------------------------------------------------

pub fn toasts(app: &App) -> El<'_> {
    if app.toasts.is_empty() {
        return Space::new(0, 0).into();
    }
    let p = palette();
    let mut col = column![].spacing(8).align_x(Alignment::Center);
    for t in &app.toasts {
        col = col.push(
            container(text(t.text.as_str()).size(size::compact()).color(p.text))
                .padding([10, 16])
                .style(style::toast),
        );
    }
    container(col)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_bottom(Length::Fill)
        .center_x(Length::Fill)
        .padding(Padding { bottom: 28.0, ..Padding::ZERO })
        .into()
}
