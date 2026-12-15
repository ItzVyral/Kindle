//! « HyperGlass » : fond translucide façon Mica/Acrylic.
//!
//! Le matériau DWM est demandé à Windows, mais il ne transparaît pas sous une
//! surface wgpu opaque. On le reproduit donc : le fond d'écran est réduit,
//! flouté et teinté une fois, puis affiché sous l'interface à la position de
//! la fenêtre sur son écran — exactement ce que fait Mica. Les surfaces de
//! la palette deviennent alors semi-transparentes.

use crate::app::{App, Message};
use crate::platform;
use iced::widget::{container, shader, stack, Space};
use iced::{Color, Element, Length, Task, Vector};
use kindle_ui::theme::palette;
use kindle_ui::widgets::media_canvas::{MediaCanvas, Source, View, Zoom};
use std::sync::Arc;

const CANVAS_ID: u64 = 0x4B49_0002;

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(Option<(u32, u32, Arc<Vec<u8>>)>),
}

#[derive(Default)]
pub struct Glass {
    enabled: bool,
    acrylic: bool,
    image: Option<(u32, u32, Arc<Vec<u8>>)>,
    loading: bool,
    window: Option<(i32, i32, i32, i32)>,
    monitor: Option<(i32, i32, i32, i32)>,
}

pub fn set_enabled(app: &mut App, on: bool) -> Task<Message> {
    kindle_ui::theme::set_glass(on);
    app.glass.enabled = on;
    app.glass.acrylic = app.settings.backdrop == kindle_core::settings::Backdrop::Acrylic;
    refresh_geometry(app);
    if !on || app.glass.image.is_some() || app.glass.loading {
        return Task::none();
    }
    app.glass.loading = true;
    Task::perform(crate::jobs::blocking(load_wallpaper), |r| Message::Glass(Msg::Loaded(r)))
}

pub fn update(app: &mut App, msg: Msg) -> Task<Message> {
    match msg {
        Msg::Loaded(img) => {
            app.glass.loading = false;
            app.glass.image = img;
            refresh_geometry(app);
            Task::none()
        }
    }
}

/// Position de la fenêtre et de son écran (après déplacement ou redimensionnement).
pub fn refresh_geometry(app: &mut App) {
    if !app.glass.enabled {
        return;
    }
    if let Some(raw) = app.main_raw {
        app.glass.window = platform::window_rect(raw);
        app.glass.monitor = platform::monitor_rect(raw);
    }
}

fn load_wallpaper() -> Option<(u32, u32, Arc<Vec<u8>>)> {
    let path = platform::wallpaper_path()?;
    let img = kindle_core::decode::thumbnail(&path, 480).ok()?;
    // Flou gaussien large sur une petite image : rapide et très doux.
    let blurred = image::imageops::blur(&img, 14.0);
    let bg = palette().background;
    let tint = [bg.r * 255.0, bg.g * 255.0, bg.b * 255.0];
    let mut out = blurred.into_raw();
    for px in out.chunks_exact_mut(4) {
        for c in 0..3 {
            px[c] = (px[c] as f32 * 0.42 + tint[c] * 0.58).round() as u8;
        }
        px[3] = 255;
    }
    Some((img.width(), img.height(), Arc::new(out)))
}

/// Couche de fond sous toute l'interface (rien si le verre est désactivé).
pub fn background<'a>(app: &'a App, body: Element<'a, Message>) -> Element<'a, Message> {
    let g = &app.glass;
    if !g.enabled {
        return body;
    }
    let base = palette();
    let solid = container(Space::new(Length::Fill, Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style { background: Some(Color { a: 1.0, ..kindle_ui::theme::color(kindle_ui::theme::tokens().color.background) }.into()), ..Default::default() });
    let mut layers = stack![solid];
    if let (Some((w, h, pixels)), Some(win), Some(mon)) = (&g.image, g.window, g.monitor) {
        let (mw, mh) = ((mon.2 - mon.0) as f32, (mon.3 - mon.1) as f32);
        let (ww, wh) = ((win.2 - win.0) as f32, (win.3 - win.1) as f32);
        // Échelle physique : le fond d'écran couvre l'écran (mode « remplir »).
        let scale = (mw / *w as f32).max(mh / *h as f32);
        let sf = if app.window_size.width > 0.0 { (ww / app.window_size.width).max(0.5) } else { 1.0 };
        let (mcx, mcy) = (mon.0 as f32 + mw / 2.0, mon.1 as f32 + mh / 2.0);
        let (wcx, wcy) = (win.0 as f32 + ww / 2.0, win.1 as f32 + wh / 2.0);
        let pan = Vector::new((mcx - wcx) / sf, (mcy - wcy) / sf);
        let view = View {
            zoom: Zoom::Scale(scale),
            pan,
            radii: [0.0; 4],
            background: base.background,
            checkerboard: false,
            opacity: if g.acrylic { 0.85 } else { 1.0 },
            ..View::default()
        };
        let source = Source::Image { key: CANVAS_ID ^ (*w as u64) << 20 ^ *h as u64, width: *w, height: *h, pixels: pixels.clone() };
        layers = layers.push(shader(MediaCanvas::<Message>::new(CANVAS_ID, source, view)).width(Length::Fill).height(Length::Fill));
    }
    layers.push(body).into()
}
