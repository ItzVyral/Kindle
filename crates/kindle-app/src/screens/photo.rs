//! Visionneuse photo (maquette 02) : ouverture instantanée (la vignette
//! s'affiche pendant le décodage), zoom fluide ancré sous le curseur,
//! panoramique à inertie, navigation dans le dossier avec préchargement des
//! voisines, pellicule, panneau d'informations (EXIF, histogramme),
//! comparaison côte à côte, diaporama, retouche légère non destructive.

use super::page_padding;
use crate::app::{App, Message};
use crate::jobs::{self, PhotoData};
use crate::thumbs::{LARGE, SMALL};
use crate::ui::{self, El};
use iced::widget::{button, column, container, horizontal_space, pick_list, row, scrollable, shader, slider, stack, text, text_input, Space};
use iced::{time, Alignment, Length, Padding, Subscription, Task, Vector};
use kindle_core::edit::{CropRect, EditState};
use kindle_core::folder::FolderNav;
use kindle_core::media;
use kindle_ui::anim::{self, Inertia};
use kindle_ui::icons::{icon, Icon};
use kindle_ui::style;
use kindle_ui::theme::{self, palette, size};
use kindle_ui::widgets::histogram;
use kindle_ui::widgets::media_canvas::{self, CanvasEvent, MediaCanvas, Source, View, ViewInfo, Zoom};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_SCALE: f32 = 32.0;
const ZOOM_STEP: f32 = 1.25;
const FILM_THUMB_W: f32 = 96.0;
const FILM_THUMB_H: f32 = 64.0;

#[derive(Debug, Clone)]
pub enum Msg {
    Next,
    Prev,
    First,
    Last,
    GoTo(usize),
    Decoded(PathBuf, Result<Arc<PhotoData>, String>),
    CompareDecoded(PathBuf, Result<Arc<PhotoData>, String>),
    Meta(PathBuf, Vec<String>, bool),
    Canvas(CanvasEvent),
    ZoomIn,
    ZoomOut,
    ZoomFit,
    ZoomActual,
    ZoomChoice(ZoomChoice),
    RotateCw,
    RotateCcw,
    FlipH,
    FlipV,
    ToggleInfo,
    ToggleEdit,
    ToggleCrop,
    CropAspect(Aspect),
    Brightness(f32),
    Contrast(f32),
    Saturation(f32),
    ResetEdit,
    Export,
    ExportTo(Option<PathBuf>),
    Exported(Result<PathBuf, String>),
    ToggleCompare,
    CompareNext,
    ComparePrev,
    ToggleSlideshow,
    SlideshowTick,
    Delete,
    Deleted(Result<PathBuf, String>),
    Copy,
    Copied(Result<(), String>),
    SetWallpaper,
    WallpaperSet(Result<(), String>),
    ToggleFavorite,
    FavoriteSet(bool),
    TagInput(String),
    AddTag,
    RemoveTag(String),
    Reveal,
    Escape,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ZoomChoice {
    Fit,
    Fill,
    Percent(u32),
}

impl std::fmt::Display for ZoomChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ZoomChoice::Fit => f.write_str("Ajuster"),
            ZoomChoice::Fill => f.write_str("Remplir"),
            ZoomChoice::Percent(p) => write!(f, "{p} %"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Aspect {
    Free,
    Original,
    Square,
    FourThree,
    ThreeTwo,
    SixteenNine,
}

impl Aspect {
    const ALL: [Aspect; 6] = [Aspect::Free, Aspect::Original, Aspect::Square, Aspect::FourThree, Aspect::ThreeTwo, Aspect::SixteenNine];
    fn ratio(self) -> Option<f32> {
        match self {
            Aspect::Free | Aspect::Original => None,
            Aspect::Square => Some(1.0),
            Aspect::FourThree => Some(4.0 / 3.0),
            Aspect::ThreeTwo => Some(3.0 / 2.0),
            Aspect::SixteenNine => Some(16.0 / 9.0),
        }
    }
}

impl std::fmt::Display for Aspect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Aspect::Free => "Libre",
            Aspect::Original => "Original",
            Aspect::Square => "1:1",
            Aspect::FourThree => "4:3",
            Aspect::ThreeTwo => "3:2",
            Aspect::SixteenNine => "16:9",
        })
    }
}

struct ZoomAnim {
    from_scale: f32,
    to_scale: f32,
    from_pan: Vector,
    to_pan: Vector,
    start: Instant,
    snap_fit: bool,
}

struct Compare {
    index: usize,
    data: Option<Arc<PhotoData>>,
    canvas: u64,
    key: u64,
}

struct EditSession {
    crop: Option<CropRect>,
    aspect: Aspect,
}

pub struct PhotoViewer {
    pub tab: u64,
    nav: FolderNav,
    current: Option<Arc<PhotoData>>,
    image_key: u64,
    error: Option<String>,
    preloaded: HashMap<PathBuf, Arc<PhotoData>>,
    inflight: HashSet<PathBuf>,
    canvas: u64,
    zoom: Zoom,
    pan: Vector,
    view: Option<ViewInfo>,
    zoom_anim: Option<ZoomAnim>,
    inertia: Option<Inertia>,
    swipe: f32,
    edit: EditState,
    session: Option<EditSession>,
    info_open: bool,
    compare: Option<Compare>,
    slideshow: bool,
    frame: usize,
    next_frame_at: Option<Instant>,
    tags: Vec<String>,
    favorite: bool,
    tag_input: String,
    overlay_until: Instant,
}

impl PhotoViewer {
    fn new(tab: u64, nav: FolderNav) -> Self {
        Self {
            tab,
            nav,
            current: None,
            image_key: media_canvas::next_id(),
            error: None,
            preloaded: HashMap::new(),
            inflight: HashSet::new(),
            canvas: media_canvas::next_id(),
            zoom: Zoom::Fit,
            pan: Vector::ZERO,
            view: None,
            zoom_anim: None,
            inertia: None,
            swipe: 0.0,
            edit: EditState::default(),
            session: None,
            info_open: true,
            compare: None,
            slideshow: false,
            frame: 0,
            next_frame_at: None,
            tags: Vec::new(),
            favorite: false,
            tag_input: String::new(),
            overlay_until: Instant::now() + Duration::from_millis(2500),
        }
    }

    pub fn current_path(&self) -> Option<&Path> {
        self.nav.current()
    }

    pub fn file_name(&self) -> String {
        self.nav
            .current()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Photo".into())
    }

    pub fn is_editing(&self) -> bool {
        self.session.is_some()
    }

    fn loaded_current(&self) -> Option<&Arc<PhotoData>> {
        let cur = self.nav.current()?;
        self.current.as_ref().filter(|d| d.path == cur)
    }

    pub fn needs_frames(&self) -> bool {
        self.zoom_anim.is_some()
            || self.inertia.as_ref().is_some_and(|i| i.is_active())
            || self.loaded_current().is_some_and(|d| d.image.frames.len() > 1)
    }

    fn reset_view(&mut self) {
        self.zoom = Zoom::Fit;
        self.pan = Vector::ZERO;
        self.zoom_anim = None;
        self.inertia = None;
        self.edit = EditState::default();
        self.session = None;
        self.frame = 0;
        self.next_frame_at = None;
    }

    fn current_scale(&self) -> Option<f32> {
        let v = self.view?;
        Some(match self.zoom {
            Zoom::Scale(s) => s,
            _ => v.scale,
        })
    }

    fn min_scale(v: &ViewInfo) -> f32 {
        v.fit_scale.min(1.0)
    }

    fn is_zoomed(&self) -> bool {
        match (self.zoom, self.view) {
            (Zoom::Fit, _) => false,
            (_, Some(v)) => v.scale > Self::min_scale(&v) * 1.001,
            _ => false,
        }
    }

    /// Zoom vers `target` en gardant immobile le point sous `anchor`
    /// (relatif au centre, px logiques).
    fn zoom_to(&mut self, target: f32, anchor: Vector, animate: bool) {
        let Some(v) = self.view else { return };
        let Some(from) = self.current_scale() else { return };
        let min = Self::min_scale(&v);
        let snap_fit = target <= min * 1.001;
        let to = target.clamp(min, MAX_SCALE);
        let ratio = to / from.max(1e-6);
        let to_pan = if snap_fit {
            Vector::ZERO
        } else {
            let p = anchor - (anchor - self.pan) * ratio;
            v.clamp_pan(p, to)
        };
        self.inertia = None;
        if animate && !anim::reduced_motion() {
            self.zoom_anim = Some(ZoomAnim { from_scale: from, to_scale: to, from_pan: self.pan, to_pan, start: Instant::now(), snap_fit });
            self.zoom = Zoom::Scale(from);
        } else {
            self.zoom_anim = None;
            self.zoom = if snap_fit { Zoom::Fit } else { Zoom::Scale(to) };
            self.pan = to_pan;
        }
    }

    pub fn on_frame(&mut self, now: Instant) {
        if let Some(a) = &self.zoom_anim {
            let t = (now.duration_since(a.start).as_secs_f32() / 0.16).min(1.0);
            let e = anim::ease_out(t);
            let scale = a.from_scale * (a.to_scale / a.from_scale).powf(e);
            self.pan = a.from_pan + (a.to_pan - a.from_pan) * e;
            self.zoom = Zoom::Scale(scale);
            if t >= 1.0 {
                if a.snap_fit {
                    self.zoom = Zoom::Fit;
                    self.pan = Vector::ZERO;
                }
                self.zoom_anim = None;
            }
        }
        if let Some(inertia) = &mut self.inertia {
            let (dx, dy) = inertia.step(now);
            if let (Some(v), Some(s)) = (self.view, match self.zoom {
                Zoom::Scale(s) => Some(s),
                _ => None,
            }) {
                let next = Vector::new(self.pan.x + dx, self.pan.y + dy);
                let clamped = v.clamp_pan(next, s);
                if (clamped.x - next.x).abs() > 0.5 && (clamped.y - next.y).abs() > 0.5 {
                    inertia.stop();
                }
                self.pan = clamped;
            }
            if !inertia.is_active() {
                self.inertia = None;
            }
        }
        // Animations (GIF, WebP, APNG).
        let frames = self.loaded_current().map(|d| d.image.frames.clone());
        if let Some(frames) = frames.filter(|f| f.len() > 1) {
            match self.next_frame_at {
                None => self.next_frame_at = Some(now + Duration::from_millis(frames[0].delay_ms.max(20) as u64)),
                Some(at) if now >= at => {
                    self.frame = (self.frame + 1) % frames.len();
                    let delay = frames[self.frame].delay_ms.max(20) as u64;
                    self.next_frame_at = Some(at.max(now - Duration::from_millis(100)) + Duration::from_millis(delay));
                }
                _ => {}
            }
        }
    }
}

// ---- Ouverture et chargement -----------------------------------------------------

/// Ouvre une photo (dans son dossier, ou dans la liste fournie).
pub fn open(app: &mut App, path: PathBuf, list: Option<Vec<PathBuf>>) -> Task<Message> {
    let nav = match list {
        Some(entries) => {
            let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
            FolderNav::from_entries(dir, entries, &path)
        }
        None => FolderNav::open(&path).unwrap_or_else(|_| {
            let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
            FolderNav::from_entries(dir, vec![path.clone()], &path)
        }),
    };
    let mut nav = Some(nav);
    let tab = app.tabs.open_viewer(|id| PhotoViewer::new(id, nav.take().expect("une seule création")));
    app.sync_caption();
    load_current(app, tab)
}

fn viewer<'a>(app: &'a mut App, tab: u64) -> Option<&'a mut PhotoViewer> {
    app.tabs.viewer_mut(tab)
}

fn decode_task(tab: u64, path: PathBuf, compare: bool) -> Task<Message> {
    let p = path.clone();
    Task::perform(jobs::decode_photo(path), move |r| {
        Message::Photo(tab, if compare { Msg::CompareDecoded(p.clone(), r) } else { Msg::Decoded(p.clone(), r) })
    })
}

/// Affiche la photo courante (préchargée ou à décoder), précharge les
/// voisines et demande les vignettes de la pellicule.
fn load_current(app: &mut App, tab: u64) -> Task<Message> {
    let radius = app.settings.preload_neighbors;
    let library = app.library.clone();
    let Some(v) = viewer(app, tab) else { return Task::none() };
    v.error = None;
    v.reset_view();
    v.overlay_until = Instant::now() + Duration::from_millis(2500);
    let Some(path) = v.nav.current().map(Path::to_path_buf) else { return Task::none() };
    let mut tasks = Vec::new();

    if let Some(data) = v.preloaded.get(&path).cloned() {
        v.current = Some(data);
        v.image_key = media_canvas::next_id();
    } else if !v.inflight.contains(&path) {
        v.inflight.insert(path.clone());
        tasks.push(decode_task(tab, path.clone(), false));
    }

    // Préchargement : les voisines les plus proches d'abord.
    let neighbors = v.nav.neighbors(radius);
    for n in &neighbors {
        if !v.preloaded.contains_key(n) && !v.inflight.contains(n) {
            v.inflight.insert(n.clone());
            tasks.push(decode_task(tab, n.clone(), false));
        }
    }
    let keep: HashSet<PathBuf> = neighbors.into_iter().chain(std::iter::once(path.clone())).collect();
    v.preloaded.retain(|p, _| keep.contains(p));

    let film = filmstrip_window(v, 9);
    let film_paths: Vec<PathBuf> = v.nav.entries()[film.0..film.1].to_vec();

    if let Some(lib) = library {
        let p = path.clone();
        tasks.push(Task::perform(
            jobs::blocking(move || (lib.tags_for(&p), lib.is_favorite(&p), p)),
            move |(tags, fav, p)| Message::Photo(tab, Msg::Meta(p, tags, fav)),
        ));
    }
    tasks.push(app.thumbs.request(film_paths, SMALL));
    tasks.push(app.thumbs.request(vec![path], LARGE));
    Task::batch(tasks)
}

/// Fenêtre de la pellicule autour de la photo courante.
fn filmstrip_window(v: &PhotoViewer, count: usize) -> (usize, usize) {
    let n = v.nav.len();
    if n <= count {
        return (0, n);
    }
    let half = count / 2;
    let start = v.nav.index().saturating_sub(half).min(n - count);
    (start, start + count)
}

fn film_count(app: &App) -> usize {
    let sidebar = if app.sidebar_open { crate::chrome::SIDEBAR_WIDTH } else { crate::chrome::SIDEBAR_COLLAPSED };
    let width = app.window_size.width - sidebar - 2.0 * super::PAGE_PADDING - 24.0 - 380.0;
    ((width / (FILM_THUMB_W + 8.0)).floor() as usize).clamp(3, 15)
}

pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    let mut subs = Vec::new();
    if let Some(v) = app.tabs.active_viewer() {
        if v.slideshow {
            let secs = app.settings.slideshow_seconds.max(1);
            subs.push(time::every(Duration::from_secs(secs)).with(v.tab).map(|(tab, _)| Message::Photo(tab, Msg::SlideshowTick)));
        }
    }
    subs
}

// ---- Mise à jour ---------------------------------------------------------------

pub fn update(app: &mut App, tab: u64, msg: Msg) -> Task<Message> {
    let preload_radius = app.settings.preload_neighbors;
    match msg {
        Msg::Next | Msg::Prev | Msg::First | Msg::Last | Msg::GoTo(_) => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            if v.session.is_some() {
                return Task::none();
            }
            match msg {
                Msg::Next => {
                    v.nav.next();
                }
                Msg::Prev => {
                    v.nav.prev();
                }
                Msg::First => {
                    v.nav.first();
                }
                Msg::Last => {
                    v.nav.last();
                }
                Msg::GoTo(i) => {
                    v.nav.go_to(i);
                }
                _ => {}
            }
            let t = load_current(app, tab);
            let _ = preload_radius;
            t
        }
        Msg::Decoded(path, result) => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            v.inflight.remove(&path);
            let is_current = v.nav.current() == Some(path.as_path());
            match result {
                Ok(data) => {
                    let (w, h) = (data.image.source_width, data.image.source_height);
                    if is_current {
                        v.current = Some(data.clone());
                        v.image_key = media_canvas::next_id();
                    }
                    v.preloaded.insert(path.clone(), data);
                    Task::done(Message::MediaInfo(path, Some(w), Some(h), None))
                }
                Err(e) => {
                    if is_current {
                        log::warn!("décodage de {} : {e}", path.display());
                        v.error = Some(e);
                    }
                    Task::none()
                }
            }
        }
        Msg::CompareDecoded(path, result) => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            if let Some(c) = &mut v.compare {
                if v.nav.entries().get(c.index) == Some(&path) {
                    c.data = result.ok();
                    c.key = media_canvas::next_id();
                }
            }
            Task::none()
        }
        Msg::Meta(path, tags, fav) => {
            if let Some(v) = viewer(app, tab) {
                if v.nav.current() == Some(path.as_path()) {
                    v.tags = tags;
                    v.favorite = fav;
                }
            }
            Task::none()
        }
        Msg::Canvas(event) => on_canvas(app, tab, event),
        Msg::ZoomIn | Msg::ZoomOut => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            let Some(s) = v.current_scale() else { return Task::none() };
            let target = if matches!(msg, Msg::ZoomIn) { s * ZOOM_STEP } else { s / ZOOM_STEP };
            v.zoom_to(target, Vector::ZERO, true);
            Task::none()
        }
        Msg::ZoomFit => {
            if let Some(v) = viewer(app, tab) {
                let min = v.view.map(|i| PhotoViewer::min_scale(&i)).unwrap_or(1.0);
                v.zoom_to(min, Vector::ZERO, true);
            }
            Task::none()
        }
        Msg::ZoomActual => {
            if let Some(v) = viewer(app, tab) {
                v.zoom_to(1.0, Vector::ZERO, true);
            }
            Task::none()
        }
        Msg::ZoomChoice(choice) => {
            if let Some(v) = viewer(app, tab) {
                match choice {
                    ZoomChoice::Fit => {
                        let min = v.view.map(|i| PhotoViewer::min_scale(&i)).unwrap_or(1.0);
                        v.zoom_to(min, Vector::ZERO, true);
                    }
                    ZoomChoice::Fill => {
                        if let Some(info) = v.view {
                            v.zoom_to(info.fill_scale, Vector::ZERO, true);
                        }
                    }
                    ZoomChoice::Percent(p) => v.zoom_to(p as f32 / 100.0, Vector::ZERO, true),
                }
            }
            Task::none()
        }
        Msg::RotateCw | Msg::RotateCcw | Msg::FlipH | Msg::FlipV => {
            if let Some(v) = viewer(app, tab) {
                match msg {
                    Msg::RotateCw => v.edit.rotation = v.edit.rotation.cw(),
                    Msg::RotateCcw => v.edit.rotation = v.edit.rotation.ccw(),
                    Msg::FlipH => v.edit.flip_h = !v.edit.flip_h,
                    _ => v.edit.flip_v = !v.edit.flip_v,
                }
                // Le recadrage est exprimé dans l'espace affiché : on le remet à zéro.
                v.edit.crop = CropRect::FULL;
                if let Some(s) = &mut v.session {
                    s.crop = s.crop.map(|_| CropRect::FULL);
                }
                v.zoom = Zoom::Fit;
                v.pan = Vector::ZERO;
            }
            Task::none()
        }
        Msg::ToggleInfo => {
            if let Some(v) = viewer(app, tab) {
                v.info_open = !v.info_open;
            }
            Task::none()
        }
        Msg::ToggleEdit => {
            if let Some(v) = viewer(app, tab) {
                if v.session.is_some() {
                    v.session = None;
                } else if v.loaded_current().is_some() {
                    v.session = Some(EditSession { crop: None, aspect: Aspect::Free });
                    v.compare = None;
                    v.slideshow = false;
                }
                v.zoom = Zoom::Fit;
                v.pan = Vector::ZERO;
            }
            Task::none()
        }
        Msg::ToggleCrop => {
            if let Some(v) = viewer(app, tab) {
                let current = v.edit.crop;
                if let Some(s) = &mut v.session {
                    match s.crop.take() {
                        // Valider le recadrage.
                        Some(c) => v.edit.crop = c.clamped(),
                        None => s.crop = Some(current),
                    }
                }
                v.zoom = Zoom::Fit;
                v.pan = Vector::ZERO;
            }
            Task::none()
        }
        Msg::CropAspect(aspect) => {
            if let Some(v) = viewer(app, tab) {
                let dims = v.loaded_current().map(|d| {
                    let (w, h) = (d.image.width as f32, d.image.height as f32);
                    if v.edit.rotation.swaps_axes() {
                        (h, w)
                    } else {
                        (w, h)
                    }
                });
                if let (Some(s), Some((w, h))) = (&mut v.session, dims) {
                    s.aspect = aspect;
                    let ratio = match aspect {
                        Aspect::Original => Some(w / h),
                        a => a.ratio(),
                    };
                    s.crop = Some(match ratio {
                        Some(r) => CropRect::centered_aspect(r, w, h),
                        None => s.crop.unwrap_or(CropRect::FULL),
                    });
                }
            }
            Task::none()
        }
        Msg::Brightness(x) | Msg::Contrast(x) | Msg::Saturation(x) => {
            if let Some(v) = viewer(app, tab) {
                match msg {
                    Msg::Brightness(_) => v.edit.adjust.brightness = x,
                    Msg::Contrast(_) => v.edit.adjust.contrast = x,
                    _ => v.edit.adjust.saturation = x,
                }
            }
            Task::none()
        }
        Msg::ResetEdit => {
            if let Some(v) = viewer(app, tab) {
                v.edit = EditState::default();
                if let Some(s) = &mut v.session {
                    s.crop = None;
                    s.aspect = Aspect::Free;
                }
            }
            Task::none()
        }
        Msg::Export => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            let Some(path) = v.nav.current() else { return Task::none() };
            // Un recadrage en cours d'édition est pris en compte.
            if let Some(s) = &mut v.session {
                if let Some(c) = s.crop.take() {
                    v.edit.crop = c.clamped();
                }
            }
            let suggested = kindle_core::edit::suggested_export_path(path);
            Task::perform(jobs::pick_export_path(suggested), move |p| Message::Photo(tab, Msg::ExportTo(p)))
        }
        Msg::ExportTo(None) => Task::none(),
        Msg::ExportTo(Some(dst)) => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            let Some(src) = v.nav.current().map(Path::to_path_buf) else { return Task::none() };
            let edit = v.edit;
            let t = app.toast("Exportation…");
            Task::batch([t, Task::perform(jobs::export_photo(src, edit, dst), move |r| Message::Photo(tab, Msg::Exported(r)))])
        }
        Msg::Exported(result) => match result {
            Ok(p) => {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                // La nouvelle image rejoint la navigation si elle est dans le même dossier.
                if let Some(v) = viewer(app, tab) {
                    let _ = v.nav.refresh();
                }
                app.toast(format!("Photo exportée : {name}"))
            }
            Err(e) => app.toast(format!("Exportation impossible : {e}")),
        },
        Msg::ToggleCompare => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            if v.compare.is_some() {
                v.compare = None;
                return Task::none();
            }
            if v.nav.len() < 2 {
                return app.toast("Il faut au moins deux photos pour comparer.");
            }
            v.session = None;
            let index = (v.nav.index() + 1) % v.nav.len();
            v.compare = Some(Compare { index, data: None, canvas: media_canvas::next_id(), key: 0 });
            let path = v.nav.entries()[index].clone();
            if let Some(d) = v.preloaded.get(&path).cloned() {
                if let Some(c) = &mut v.compare {
                    c.data = Some(d);
                    c.key = media_canvas::next_id();
                }
                return Task::none();
            }
            decode_task(tab, path, true)
        }
        Msg::CompareNext | Msg::ComparePrev => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            let n = v.nav.len();
            let Some(c) = &mut v.compare else { return Task::none() };
            c.index = if matches!(msg, Msg::CompareNext) { (c.index + 1) % n } else { (c.index + n - 1) % n };
            c.data = None;
            let path = v.nav.entries()[c.index].clone();
            decode_task(tab, path, true)
        }
        Msg::ToggleSlideshow => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            v.slideshow = !v.slideshow;
            let on = v.slideshow;
            if on {
                v.session = None;
                v.compare = None;
                let t = app.set_fullscreen(true);
                Task::batch([t, app.toast("Diaporama — Espace pour arrêter")])
            } else {
                Task::none()
            }
        }
        Msg::SlideshowTick => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            if !v.slideshow {
                return Task::none();
            }
            v.nav.next();
            load_current(app, tab)
        }
        Msg::Delete => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            let Some(path) = v.nav.current().map(Path::to_path_buf) else { return Task::none() };
            Task::perform(jobs::move_to_trash(path), move |r| Message::Photo(tab, Msg::Deleted(r)))
        }
        Msg::Deleted(result) => match result {
            Ok(path) => {
                app.thumbs.invalidate(&path);
                if let Some(lib) = app.library.clone() {
                    let p = path.clone();
                    std::thread::spawn(move || {
                        let _ = lib.forget(&p);
                    });
                }
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let t = app.toast(format!("« {name} » mise à la corbeille."));
                let Some(v) = viewer(app, tab) else { return t };
                v.nav.remove(&path);
                v.preloaded.remove(&path);
                if v.nav.is_empty() {
                    let close = app.tabs.index_of(tab).map(Message::CloseTab);
                    return Task::batch([t, close.map(Task::done).unwrap_or_else(Task::none)]);
                }
                Task::batch([t, load_current(app, tab), Task::done(Message::RefreshRecents)])
            }
            Err(e) => app.toast(format!("Suppression impossible : {e}")),
        },
        Msg::Copy => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            let Some(d) = v.loaded_current() else { return Task::none() };
            let image = d.image.clone();
            Task::perform(jobs::copy_image(image), move |r| Message::Photo(tab, Msg::Copied(r)))
        }
        Msg::Copied(r) => match r {
            Ok(()) => app.toast("Image copiée dans le presse-papiers."),
            Err(e) => app.toast(format!("Copie impossible : {e}")),
        },
        Msg::SetWallpaper => {
            let Some(path) = viewer(app, tab).and_then(|v| v.nav.current().map(Path::to_path_buf)) else { return Task::none() };
            Task::perform(jobs::set_wallpaper(path), move |r| Message::Photo(tab, Msg::WallpaperSet(r)))
        }
        Msg::WallpaperSet(r) => match r {
            Ok(()) => app.toast("Fond d'écran défini."),
            Err(e) => app.toast(format!("Fond d'écran impossible : {e}")),
        },
        Msg::ToggleFavorite => {
            let Some(lib) = app.library.clone() else { return Task::none() };
            let Some(path) = viewer(app, tab).and_then(|v| v.nav.current().map(Path::to_path_buf)) else { return Task::none() };
            Task::perform(jobs::blocking(move || lib.toggle_favorite(&path).unwrap_or(false)), move |f| {
                Message::Photo(tab, Msg::FavoriteSet(f))
            })
        }
        Msg::FavoriteSet(f) => {
            if let Some(v) = viewer(app, tab) {
                v.favorite = f;
            }
            Task::none()
        }
        Msg::TagInput(s) => {
            if let Some(v) = viewer(app, tab) {
                v.tag_input = s;
            }
            Task::none()
        }
        Msg::AddTag => {
            let Some(lib) = app.library.clone() else { return Task::none() };
            let Some(v) = viewer(app, tab) else { return Task::none() };
            let tag = v.tag_input.trim().to_string();
            v.tag_input.clear();
            let Some(path) = v.nav.current().map(Path::to_path_buf) else { return Task::none() };
            if tag.is_empty() || v.tags.contains(&tag) {
                return Task::none();
            }
            Task::perform(
                jobs::blocking(move || {
                    let _ = lib.add_tag(&path, &tag);
                    (lib.tags_for(&path), lib.is_favorite(&path), path)
                }),
                move |(tags, fav, p)| Message::Photo(tab, Msg::Meta(p, tags, fav)),
            )
        }
        Msg::RemoveTag(tag) => {
            let Some(lib) = app.library.clone() else { return Task::none() };
            let Some(path) = viewer(app, tab).and_then(|v| v.nav.current().map(Path::to_path_buf)) else { return Task::none() };
            Task::perform(
                jobs::blocking(move || {
                    let _ = lib.remove_tag(&path, &tag);
                    (lib.tags_for(&path), lib.is_favorite(&path), path)
                }),
                move |(tags, fav, p)| Message::Photo(tab, Msg::Meta(p, tags, fav)),
            )
        }
        Msg::Reveal => {
            if let Some(p) = viewer(app, tab).and_then(|v| v.nav.current().map(Path::to_path_buf)) {
                crate::platform::reveal_in_file_manager(&p);
            }
            Task::none()
        }
        Msg::Escape => {
            let Some(v) = viewer(app, tab) else { return Task::none() };
            if v.slideshow {
                v.slideshow = false;
            } else if let Some(s) = &mut v.session {
                if s.crop.is_some() {
                    s.crop = None;
                } else {
                    v.session = None;
                }
            } else if v.compare.is_some() {
                v.compare = None;
            } else if v.is_zoomed() {
                v.zoom_to(0.0, Vector::ZERO, true);
            }
            Task::none()
        }
    }
}

fn on_canvas(app: &mut App, tab: u64, event: CanvasEvent) -> Task<Message> {
    let Some(v) = viewer(app, tab) else { return Task::none() };
    match event {
        CanvasEvent::View(info) => {
            v.view = Some(info);
            if let Zoom::Scale(s) = v.zoom {
                v.pan = info.clamp_pan(v.pan, s);
            }
        }
        CanvasEvent::Wheel { steps, anchor, view } => {
            v.view = Some(view);
            let from = v.zoom_anim.as_ref().map(|a| a.to_scale).or_else(|| v.current_scale()).unwrap_or(view.scale);
            let target = from * ZOOM_STEP.powf(steps);
            v.zoom_anim = None;
            v.zoom = Zoom::Scale(view.scale);
            v.zoom_to(target, anchor, true);
        }
        CanvasEvent::Pinch { factor, anchor, view } => {
            v.view = Some(view);
            v.zoom = Zoom::Scale(view.scale);
            v.zoom_to(view.scale * factor, anchor, false);
        }
        CanvasEvent::Drag { delta, view } => {
            v.view = Some(view);
            v.inertia = None;
            if v.is_zoomed() {
                let s = view.scale;
                v.zoom = Zoom::Scale(s);
                v.pan = view.clamp_pan(v.pan + delta, s);
            } else {
                v.swipe += delta.x;
            }
        }
        CanvasEvent::DragEnd { velocity, view } => {
            v.view = Some(view);
            if v.is_zoomed() {
                if velocity.x.hypot(velocity.y) > 60.0 && !anim::reduced_motion() {
                    v.inertia = Some(Inertia::launch(velocity.x, velocity.y, Instant::now()));
                }
            } else {
                let swipe = std::mem::take(&mut v.swipe);
                if swipe.abs() > 80.0 && v.session.is_none() {
                    return update(app, tab, if swipe < 0.0 { Msg::Next } else { Msg::Prev });
                }
            }
        }
        CanvasEvent::DoubleClick => {
            if v.is_zoomed() {
                v.zoom_to(0.0, Vector::ZERO, true);
            } else if let Some(info) = v.view {
                let target = if info.fit_scale < 0.95 { 1.0 } else { info.fit_scale * 2.0 };
                v.zoom_to(target, Vector::ZERO, true);
            }
        }
        CanvasEvent::Crop(rect) => {
            if let Some(s) = &mut v.session {
                s.crop = Some(rect);
            }
        }
        CanvasEvent::Moved => {
            v.overlay_until = Instant::now() + Duration::from_millis(2500);
        }
        CanvasEvent::Click | CanvasEvent::RightClick => {}
    }
    Task::none()
}

// ---- Vue -------------------------------------------------------------------------

fn source_of(v: &PhotoViewer, app: &App) -> Source {
    if let Some(d) = v.loaded_current() {
        let img = &d.image;
        let pixels = if img.frames.len() > 1 { img.frames[v.frame.min(img.frames.len() - 1)].pixels.clone() } else { img.pixels.clone() };
        return Source::Image { key: v.image_key.wrapping_add(v.frame as u64), width: img.width, height: img.height, pixels };
    }
    // Pendant le décodage : la vignette, agrandie (ouverture instantanée).
    if let Some(t) = v.nav.current().and_then(|p| app.thumbs.best(p)) {
        return Source::Image { key: t.key, width: t.width, height: t.height, pixels: t.pixels.clone() };
    }
    Source::None
}

fn canvas_view(v: &PhotoViewer, app: &App, radii: [f32; 4], background: iced::Color) -> View {
    let p = palette();
    let loading = v.loaded_current().is_none();
    let crop_edit = v.session.as_ref().and_then(|s| s.crop);
    View {
        zoom: if loading { Zoom::Fit } else { v.zoom },
        pan: if loading { Vector::ZERO } else { v.pan },
        edit: v.edit,
        crop_edit,
        radii,
        background,
        accent: p.accent,
        opacity: 1.0,
        // La vignette provisoire est agrandie à la taille de la photo.
        allow_upscale: loading,
        aspect_hint: None,
        checkerboard: true,
        scale_factor: app.scale_factor,
    }
}

fn main_canvas<'a>(app: &'a App, v: &'a PhotoViewer, radii: [f32; 4], background: iced::Color) -> El<'a> {
    let tab = v.tab;
    let canvas = MediaCanvas::new(v.canvas, source_of(v, app), canvas_view(v, app, radii, background))
        .on_event(move |e| Message::Photo(tab, Msg::Canvas(e)));
    let mut layers = stack![shader(canvas).width(Length::Fill).height(Length::Fill)];
    if let Some(err) = &v.error {
        let p = palette();
        layers = layers.push(
            container(
                column![
                    icon(Icon::Image, 28.0, p.muted),
                    ui::heading("Impossible d'afficher cette image"),
                    ui::muted(err.clone()),
                ]
                .spacing(8)
                .align_x(Alignment::Center),
            )
            .center(Length::Fill),
        );
    }
    layers.into()
}

fn arrows<'a>(v: &PhotoViewer) -> El<'a> {
    let p = palette();
    let tab = v.tab;
    let arrow = |ic: Icon, msg: Msg| {
        button(container(icon(ic, 18.0, p.text)).center(Length::Fill))
            .width(36)
            .height(36)
            .padding(0)
            .style(style::on_media)
            .on_press(Message::Photo(tab, msg))
    };
    if v.nav.len() < 2 || v.session.is_some() {
        return Space::new(0, 0).into();
    }
    container(row![arrow(Icon::ChevronLeftLg, Msg::Prev), horizontal_space(), arrow(Icon::ChevronRightLg, Msg::Next)].align_y(Alignment::Center))
        .padding([0, 12])
        .center_y(Length::Fill)
        .width(Length::Fill)
        .into()
}

pub fn view<'a>(app: &'a App, v: &'a PhotoViewer) -> El<'a> {
    if app.fullscreen {
        return fullscreen_view(app, v);
    }
    let p = palette();
    let tab = v.tab;
    let path = v.nav.current();
    let stem = path.and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut crumbs = vec!["Photos".to_string()];
    if let Some(parent) = path.and_then(|p| p.parent()).and_then(|p| p.file_name()) {
        crumbs.push(parent.to_string_lossy().into_owned());
    }
    crumbs.push(v.file_name());

    let actions = row![
        ui::icon_button_colored(
            Icon::Star,
            if v.favorite { "Retirer des favoris" } else { "Ajouter aux favoris" },
            Some(Message::Photo(tab, Msg::ToggleFavorite)),
            if v.favorite { p.accent } else { p.text },
            18.0
        ),
        ui::icon_button(Icon::Copy, "Copier (Ctrl+C)", Some(Message::Photo(tab, Msg::Copy))),
        ui::icon_button(Icon::Monitor, "Définir comme fond d'écran", Some(Message::Photo(tab, Msg::SetWallpaper))),
        ui::icon_button(Icon::Trash, "Mettre à la corbeille (Suppr)", Some(Message::Photo(tab, Msg::Delete))),
        ui::icon_button(Icon::FolderOpen, "Afficher dans l'Explorateur", Some(Message::Photo(tab, Msg::Reveal))),
        ui::hspace(4.0),
        ui::icon_button_colored(Icon::Columns, "Comparer (C)", Some(Message::Photo(tab, Msg::ToggleCompare)), if v.compare.is_some() { p.accent } else { p.text }, 18.0),
        ui::icon_button_colored(Icon::Sliders, "Retoucher (E)", Some(Message::Photo(tab, Msg::ToggleEdit)), if v.session.is_some() { p.accent } else { p.text }, 18.0),
        ui::icon_button(Icon::Play, "Diaporama (Espace)", Some(Message::Photo(tab, Msg::ToggleSlideshow))),
        ui::icon_button(Icon::Fullscreen, "Plein écran (F)", Some(Message::ToggleFullscreen)),
        ui::hspace(8.0),
        ui::secondary_button(Some(Icon::Info), "Infos", Some(Message::Photo(tab, Msg::ToggleInfo))),
    ]
    .spacing(2)
    .align_y(Alignment::Center);

    let header = ui::page_header(stem, Some(ui::breadcrumb(crumbs)), Some(actions.into()));

    // Zone image (simple ou comparaison) avec flèches.
    let r = style::r_lg();
    let image_area: El = match &v.compare {
        Some(c) => {
            let right_source = match &c.data {
                Some(d) => Source::Image { key: c.key, width: d.image.width, height: d.image.height, pixels: d.image.pixels.clone() },
                None => v.nav.entries().get(c.index).and_then(|p| app.thumbs.best(p)).map(|t| Source::Image {
                    key: t.key,
                    width: t.width,
                    height: t.height,
                    pixels: t.pixels.clone(),
                }).unwrap_or_default(),
            };
            let mut right_view = canvas_view(v, app, [r; 4], p.surface);
            right_view.edit = EditState::default();
            right_view.crop_edit = None;
            if c.data.is_none() {
                right_view.zoom = Zoom::Fit;
                right_view.pan = Vector::ZERO;
                right_view.allow_upscale = true;
            }
            let right_canvas = MediaCanvas::new(c.canvas, right_source, right_view).on_event(move |e| Message::Photo(tab, Msg::Canvas(e)));
            let name = v.nav.entries().get(c.index).and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let label = |s: String| container(text(s).size(size::caption()).font(theme::semibold()).color(p.text)).padding([4, 10]).style(style::badge);
            let compare_nav = row![
                ui::icon_button(Icon::ChevronLeftLg, "Photo précédente à comparer", Some(Message::Photo(tab, Msg::ComparePrev))),
                ui::icon_button(Icon::ChevronRightLg, "Photo suivante à comparer", Some(Message::Photo(tab, Msg::CompareNext))),
            ];
            row![
                stack![main_canvas(app, v, [r; 4], p.surface), container(label(v.file_name())).padding(12)],
                stack![
                    shader(right_canvas).width(Length::Fill).height(Length::Fill),
                    container(row![label(name), horizontal_space(), container(compare_nav).style(style::badge)].align_y(Alignment::Center)).padding(12),
                ],
            ]
            .spacing(12)
            .into()
        }
        None => stack![main_canvas(app, v, [r; 4], p.surface), arrows(v)].into(),
    };

    let mut main = row![container(image_area).width(Length::Fill).height(Length::Fill)].spacing(16);
    if v.session.is_some() {
        main = main.push(edit_panel(v));
    } else if v.info_open && v.compare.is_none() {
        main = main.push(info_panel(app, v));
    }

    let col = column![header, ui::vspace(18.0), main.height(Length::Fill), ui::vspace(16.0), filmstrip(app, v), ui::vspace(28.0)];
    container(col).padding(page_padding()).width(Length::Fill).height(Length::Fill).into()
}

fn fullscreen_view<'a>(app: &'a App, v: &'a PhotoViewer) -> El<'a> {
    let p = palette();
    let mut layers = stack![main_canvas(app, v, [0.0; 4], iced::Color::BLACK)];
    if Instant::now() < v.overlay_until || v.slideshow {
        layers = layers.push(arrows(v));
        let subtitle = if v.slideshow { "Diaporama · Espace pour arrêter" } else { "Plein écran · Échap pour quitter" };
        let card = container(
            column![
                text(v.file_name()).size(size::body()).font(theme::semibold()).color(p.text),
                text(format!("{} · {} / {}", subtitle, v.nav.index() + 1, v.nav.len())).size(size::caption()).color(p.muted),
            ]
            .spacing(6),
        )
        .padding([12, 14])
        .style(style::overlay_bar);
        layers = layers.push(container(card).padding(Padding { top: 28.0, left: 36.0, ..Padding::ZERO }));
    }
    layers.into()
}

fn info_row<'a>(label: &'a str, value: String) -> El<'a> {
    column![ui::caption(label), text(value).size(size::body()).font(theme::semibold()).color(palette().text)].spacing(6).into()
}

fn info_panel<'a>(app: &'a App, v: &'a PhotoViewer) -> El<'a> {
    let p = palette();
    let tab = v.tab;
    let close = ui::icon_button_colored(Icon::Close, "Fermer", Some(Message::Photo(tab, Msg::ToggleInfo)), p.muted, 14.0);
    let mut col = column![row![ui::heading("Informations"), horizontal_space(), close].align_y(Alignment::Center)].spacing(14);
    let sep = || container(ui::divider()).padding(Padding { top: 2.0, ..Padding::ZERO });
    col = col.push(sep());
    col = col.push(info_row("Fichier", v.file_name()));
    if let Some(d) = v.loaded_current() {
        col = col.push(sep());
        let (w, h) = v.edit.output_size(d.image.source_width, d.image.source_height);
        col = col.push(info_row("Dimensions", format!("{} × {} px", media::group_thousands(w as u64), media::group_thousands(h as u64))));
        col = col.push(sep());
        col = col.push(info_row("Format", format!("{} · {}", media::format_name(&d.path), media::human_size(d.file_size))));
        if let Some(exif) = &d.exif {
            if let Some(date) = &exif.date_taken {
                col = col.push(sep());
                col = col.push(info_row("Date de prise de vue", date.clone()));
            }
            if let Some(cam) = &exif.camera {
                col = col.push(sep());
                col = col.push(info_row("Appareil", cam.clone()));
            }
            if let Some(lens) = &exif.lens {
                col = col.push(sep());
                col = col.push(info_row("Objectif", lens.clone()));
            }
            let shot: Vec<String> = [&exif.exposure, &exif.aperture, &exif.iso, &exif.focal_length].into_iter().flatten().cloned().collect();
            if !shot.is_empty() {
                col = col.push(sep());
                col = col.push(info_row("Exposition", shot.join(" · ")));
            }
            if let Some(gps) = &exif.gps {
                col = col.push(sep());
                col = col.push(info_row("Coordonnées", gps.clone()));
            }
        }
        col = col.push(sep());
        col = col.push(column![ui::caption("Histogramme"), container(histogram(d.histogram.clone()).width(Length::Fill).height(64))].spacing(8));
    } else if v.error.is_none() {
        col = col.push(ui::caption("Chargement…"));
    }
    if let Some(path) = v.nav.current() {
        let parts: Vec<String> = path
            .parent()
            .map(|d| d.components().rev().take(2).collect::<Vec<_>>().into_iter().rev().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        col = col.push(sep());
        col = col.push(info_row("Emplacement", parts.join(" / ")));
    }

    // Étiquettes.
    col = col.push(sep());
    let mut chips = row![].spacing(6);
    for t in &v.tags {
        let c = theme::tag_color(t);
        chips = chips.push(
            button(row![text(t.clone()).size(size::micro()).font(theme::semibold()).color(c), icon(Icon::Close, 8.0, c)].spacing(6).align_y(Alignment::Center))
                .padding([3, 9])
                .style(move |th, st| {
                    let mut s = style::ghost(th, st);
                    s.background = Some(style::alpha(c, 0.16).into());
                    s.border.radius = 999.0.into();
                    s
                })
                .on_press(Message::Photo(tab, Msg::RemoveTag(t.clone()))),
        );
    }
    let input = text_input("Ajouter une étiquette", &v.tag_input)
        .on_input(move |s| Message::Photo(tab, Msg::TagInput(s)))
        .on_submit(Message::Photo(tab, Msg::AddTag))
        .size(size::compact())
        .padding([7, 10])
        .style(style::search_input);
    col = col.push(column![ui::caption("Étiquettes"), chips.wrap(), input].spacing(8));

    let _ = app;
    container(scrollable(col.padding(Padding { right: 6.0, ..Padding::ZERO })).style(style::scroll).height(Length::Fill))
        .width(246)
        .height(Length::Fill)
        .padding(Padding { top: 16.0, right: 10.0, bottom: 16.0, left: 16.0 })
        .style(style::surface)
        .into()
}

fn edit_panel<'a>(v: &'a PhotoViewer) -> El<'a> {
    let p = palette();
    let tab = v.tab;
    let session = v.session.as_ref();
    let cropping = session.is_some_and(|s| s.crop.is_some());
    let adjust = v.edit.adjust;
    let slider_row = |label: &'a str, value: f32, f: fn(f32) -> Msg| -> El<'a> {
        column![
            row![ui::caption(label), horizontal_space(), ui::caption(format!("{:+}", (value * 100.0).round() as i32))],
            slider(-1.0..=1.0, value, move |x| Message::Photo(tab, f(x))).step(0.01_f32).style(style::slider),
        ]
        .spacing(6)
        .into()
    };
    let mut aspects = column![].spacing(6);
    if cropping {
        let current = session.map(|s| s.aspect).unwrap_or(Aspect::Free);
        let mut line = row![].spacing(6);
        for (i, a) in Aspect::ALL.into_iter().enumerate() {
            line = line.push(
                button(text(a.to_string()).size(size::caption()).font(theme::semibold()))
                    .padding([5, 8])
                    .style(style::segment(current == a))
                    .on_press(Message::Photo(tab, Msg::CropAspect(a))),
            );
            if i == 2 {
                aspects = aspects.push(line);
                line = row![].spacing(6);
            }
        }
        aspects = aspects.push(line);
    }
    let col = column![
        row![ui::heading("Retouche"), horizontal_space(), ui::icon_button_colored(Icon::Close, "Terminer", Some(Message::Photo(tab, Msg::ToggleEdit)), p.muted, 14.0)]
            .align_y(Alignment::Center),
        ui::caption("Non destructive : l'original n'est jamais modifié."),
        ui::divider(),
        ui::caption("Orientation"),
        row![
            ui::icon_button(Icon::Undo, "Rotation antihoraire", Some(Message::Photo(tab, Msg::RotateCcw))),
            ui::icon_button(Icon::Rotate, "Rotation horaire", Some(Message::Photo(tab, Msg::RotateCw))),
            ui::icon_button(Icon::Flip, "Miroir horizontal", Some(Message::Photo(tab, Msg::FlipH))),
            ui::with_tooltip(
                button(container(icon(Icon::Flip, 18.0, p.text)).center(Length::Fill)).width(34).height(34).padding(0).style(style::ghost).on_press(Message::Photo(tab, Msg::FlipV)),
                "Miroir vertical"
            ),
        ]
        .spacing(4),
        ui::toggle_button(Icon::Crop, if cropping { "Valider le recadrage" } else { "Recadrer" }, cropping, Message::Photo(tab, Msg::ToggleCrop)),
        aspects,
        ui::divider(),
        slider_row("Luminosité", adjust.brightness, Msg::Brightness),
        slider_row("Contraste", adjust.contrast, Msg::Contrast),
        slider_row("Saturation", adjust.saturation, Msg::Saturation),
        ui::divider(),
        row![
            ui::secondary_button(Some(Icon::Undo), "Réinitialiser", Some(Message::Photo(tab, Msg::ResetEdit))),
            horizontal_space(),
        ],
        ui::primary_button(Some(Icon::Download), "Exporter…", Message::Photo(tab, Msg::Export)),
    ]
    .spacing(12);
    container(scrollable(col).style(style::scroll).height(Length::Fill))
        .width(246)
        .height(Length::Fill)
        .padding(16)
        .style(style::surface)
        .into()
}

fn filmstrip<'a>(app: &'a App, v: &'a PhotoViewer) -> El<'a> {
    let p = palette();
    let tab = v.tab;
    let (start, end) = filmstrip_window(v, film_count(app));
    let mut thumbs = row![].spacing(8).align_y(Alignment::Start);
    for i in start..end {
        let path = &v.nav.entries()[i];
        let selected = i == v.nav.index();
        let t = ui::thumbnail(ui::thumb_id(path, 3), app.thumbs.get(path, SMALL), Length::Fixed(FILM_THUMB_W), Length::Fixed(FILM_THUMB_H), [8.0; 4]);
        let framed: El = if selected {
            stack![t, container(Space::new(FILM_THUMB_W, FILM_THUMB_H)).style(style::selected_outline)].into()
        } else {
            t
        };
        let label = text(format!("{:02}", i + 1)).size(size::micro()).color(if selected { p.accent } else { p.muted });
        thumbs = thumbs.push(
            button(column![framed, container(label).padding(Padding { left: 2.0, ..Padding::ZERO })].spacing(6))
                .padding(0)
                .style(|_, _| button::Style::default())
                .on_press(Message::Photo(tab, Msg::GoTo(i))),
        );
    }
    let percent = v.view.map(|i| format!("{} %", (i.scale * 100.0).round() as i32)).unwrap_or_else(|| "—".into());
    let choices = vec![ZoomChoice::Fit, ZoomChoice::Fill, ZoomChoice::Percent(50), ZoomChoice::Percent(100), ZoomChoice::Percent(200), ZoomChoice::Percent(400)];
    let zoom = stack![
        pick_list(choices, None::<ZoomChoice>, move |c| Message::Photo(tab, Msg::ZoomChoice(c)))
            .placeholder(percent)
            .handle(pick_list::Handle::None)
            .padding(Padding { top: 9.0, right: 14.0, bottom: 9.0, left: 36.0 })
            .text_size(size::body())
            .font(theme::semibold())
            .style(|t, s| {
                let mut st = style::pick(t, s);
                st.placeholder_color = palette().text;
                st
            })
            .menu_style(style::menu),
        container(icon(Icon::ChevronDown, 14.0, p.text)).padding(Padding { left: 14.0, ..Padding::ZERO }).center_y(36),
    ];
    let bar = row![
        thumbs,
        horizontal_space(),
        text(format!("{:02} / {:02}", v.nav.index() + 1, v.nav.len())).size(size::compact()).color(p.muted),
        ui::hspace(48.0),
        zoom,
        ui::hspace(16.0),
        ui::secondary_button(Some(Icon::Rotate), "Rotation", Some(Message::Photo(tab, Msg::RotateCw))),
        ui::hspace(19.0),
    ]
    .align_y(Alignment::Center);
    container(bar)
        .padding(Padding { top: 12.0, right: 16.0, bottom: 10.0, left: 12.0 })
        .height(106)
        .width(Length::Fill)
        .style(style::surface)
        .into()
}
