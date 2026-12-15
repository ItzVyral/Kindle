//! Lecteur vidéo (maquettes 03 et 06B) : rendu libmpv dans une texture,
//! barre de contrôle flottante qui se masque après 2 s d'inactivité,
//! aperçu au survol de la barre de lecture, chapitres, vitesse 0,25×–4×,
//! boucle A-B, image par image, capture, reprise de lecture, file
//! d'attente, Picture-in-Picture et contrôles multimédia de Windows.

use super::page_padding;
use crate::app::{App, Message};
use crate::jobs;
use crate::platform::media_keys::MediaKey;
use crate::ui::{self, El};
use iced::widget::{button, column, container, horizontal_space, mouse_area, row, scrollable, shader, slider, stack, text, Space};
use iced::{time, window, Alignment, Color, Length, Padding, Size, Subscription, Task};
use kindle_core::media::{self, MediaKind};
use kindle_core::timefmt;
use kindle_core::video::{PlaybackState, Player, PlayerOptions, SeekAt, SharedFrame, ThumbRequest, ThumbResult, Thumbnailer, TrackKind};
use kindle_ui::icons::{icon, Icon};
use kindle_ui::style;
use kindle_ui::theme::{self, palette, size};
use kindle_ui::widgets::media_canvas::{self, CanvasEvent, MediaCanvas, Source, View, Zoom};
use kindle_ui::widgets::seek_bar::{seek_bar, Hover};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SPEEDS: [f64; 10] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0];
const CONTROLS_HIDE: Duration = Duration::from_millis(2000);
const PREVIEW_W: u32 = 344;
const PREVIEW_H: u32 = 188;

#[derive(Debug, Clone)]
pub enum Msg {
    Updated,
    Load(PathBuf, Option<f64>),
    TogglePause,
    SeekRelative(f64),
    SeekFraction(f32),
    SeekDrag(f32),
    SeekRelease(f32),
    SeekHover(Option<Hover>),
    Preview(Arc<ThumbResult>),
    Volume(f64),
    VolumeDelta(f64),
    ToggleMute,
    VolumeHover(bool),
    FrameStep,
    FrameBack,
    Speed(f64),
    SpeedStep(i32),
    CycleAbLoop,
    ClearAbLoop,
    ToggleLoop,
    CycleSubtitles,
    CycleAudio,
    SubTrack(Option<i64>),
    AudioTrack(Option<i64>),
    PickSubtitle,
    SubtitlePicked(Option<PathBuf>),
    Chapter(i64),
    Screenshot,
    TogglePip,
    PipOpened(window::Id),
    PipRaw(u64),
    PipClosed(window::Id),
    PipHover(bool),
    Next,
    Previous,
    PlayIndex(usize),
    Enqueue,
    Enqueued(Vec<PathBuf>),
    RemoveFromQueue(usize),
    ToggleInfo,
    ToggleQueue,
    ToggleMenu,
    ClosePanels,
    BarHover(bool),
    Canvas(CanvasEvent),
    PipCanvas(CanvasEvent),
    Tick,
    Heartbeat,
    Frame,
    Stop,
    Shutdown,
}

pub struct VideoScreen {
    player: Option<Player>,
    player_error: Option<String>,
    updated: Arc<AtomicBool>,
    target: Arc<Mutex<Option<(u32, u32)>>>,
    pub queue: Vec<PathBuf>,
    pub index: usize,
    state: PlaybackState,
    frame: Option<SharedFrame>,
    canvas: u64,
    pip_canvas: u64,
    controls_until: Instant,
    bar_hover: bool,
    volume_hover: bool,
    hover: Option<Hover>,
    seeking: Option<f32>,
    preview_thumbnailer: Option<Thumbnailer>,
    previews: HashMap<u64, (u32, u32, Arc<Vec<u8>>, u64)>,
    preview_tag: u64,
    info_open: bool,
    queue_open: bool,
    menu_open: bool,
    pip_hover: bool,
    pip_dragging: bool,
    last_save: Instant,
    last_eof: bool,
}

impl VideoScreen {
    pub fn new() -> Self {
        Self {
            player: None,
            player_error: None,
            updated: Arc::new(AtomicBool::new(false)),
            target: Arc::new(Mutex::new(None)),
            queue: Vec::new(),
            index: 0,
            state: PlaybackState::default(),
            frame: None,
            canvas: media_canvas::next_id(),
            pip_canvas: media_canvas::next_id(),
            controls_until: Instant::now() + CONTROLS_HIDE,
            bar_hover: false,
            volume_hover: false,
            hover: None,
            seeking: None,
            preview_thumbnailer: None,
            previews: HashMap::new(),
            preview_tag: 0,
            info_open: false,
            queue_open: false,
            menu_open: false,
            pip_hover: false,
            pip_dragging: false,
            last_save: Instant::now(),
            last_eof: false,
        }
    }

    pub fn current_path(&self) -> Option<PathBuf> {
        self.queue.get(self.index).cloned()
    }

    pub fn title(&self) -> String {
        if let Some(t) = self.state.title.as_deref().filter(|t| !t.is_empty()) {
            // mpv renvoie le nom de fichier quand il n'y a pas de titre : on enlève l'extension.
            let p = Path::new(t);
            if media::kind_of(p) == Some(MediaKind::Video) {
                return p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| t.to_string());
            }
            return t.to_string();
        }
        self.current_path()
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "Lecteur vidéo".into())
    }

    pub fn tab_title(&self) -> String {
        self.current_path()
            .and_then(|p| p.file_name().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "Lecteur vidéo".into())
    }

    pub fn needs_frames(&self) -> bool {
        false
    }

    pub fn set_hardware_decoding(&self, on: bool) {
        if let Some(p) = &self.player {
            p.set_hardware_decoding(on);
        }
    }

    pub fn set_subtitle_scale(&self, scale: f64) {
        if let Some(p) = &self.player {
            p.set_subtitle_scale(scale);
        }
    }

    fn playing(&self) -> bool {
        self.state.loaded && !self.state.paused && !self.state.eof
    }

    fn controls_visible(&self) -> bool {
        !self.playing() || self.bar_hover || self.menu_open || self.seeking.is_some() || Instant::now() < self.controls_until
    }

    fn poke(&mut self) {
        self.controls_until = Instant::now() + CONTROLS_HIDE;
    }

    fn duration(&self) -> f64 {
        self.state.duration.max(0.0)
    }
}

impl Default for VideoScreen {
    fn default() -> Self {
        Self::new()
    }
}

fn ensure_player(app: &mut App) -> bool {
    let v = &mut app.video;
    if v.player.is_some() {
        return true;
    }
    if !Player::is_available() {
        v.player_error = Some(
            "La bibliothèque libmpv (libmpv-2.dll) est introuvable. Placez-la à côté de kindle.exe ou indiquez son chemin avec la variable KINDLE_LIBMPV."
                .into(),
        );
        return false;
    }
    let flag = v.updated.clone();
    let opts = PlayerOptions {
        hardware_decoding: app.settings.hardware_decoding,
        volume: app.settings.volume,
        muted: app.settings.muted,
        subtitle_scale: app.settings.subtitle_scale,
    };
    match Player::new(opts, move || {
        // Un seul message en attente à la fois : l'interface lit l'état le plus récent.
        if !flag.swap(true, Ordering::AcqRel) {
            crate::bus::send(Message::Video(Msg::Updated));
        }
    }) {
        Ok(p) => {
            v.player = Some(p);
            v.player_error = None;
            true
        }
        Err(e) => {
            log::error!("mpv : {e}");
            v.player_error = Some(format!("Le lecteur n'a pas pu démarrer : {e}"));
            false
        }
    }
}

/// Ouvre des vidéos : elles remplacent la file et la première est lue.
pub fn open(app: &mut App, paths: Vec<PathBuf>) -> Task<Message> {
    let save = save_position(app);
    app.video.queue = paths;
    app.video.index = 0;
    app.tabs.focus_player();
    app.sync_caption();
    Task::batch([save, play_current(app)])
}

fn play_current(app: &mut App) -> Task<Message> {
    let Some(path) = app.video.current_path() else { return Task::none() };
    app.video.previews.clear();
    app.video.frame = None;
    app.video.state = PlaybackState::default();
    app.video.last_eof = false;
    if !ensure_player(app) {
        return Task::none();
    }
    match (app.settings.resume_playback, app.library.clone()) {
        (true, Some(lib)) => {
            let p = path.clone();
            Task::perform(jobs::blocking(move || lib.position(&p)), move |pos| Message::Video(Msg::Load(path.clone(), pos)))
        }
        _ => Task::done(Message::Video(Msg::Load(path, None))),
    }
}

/// Mémorise la position de lecture de la vidéo courante.
fn save_position(app: &mut App) -> Task<Message> {
    let (Some(lib), Some(path)) = (app.library.clone(), app.video.current_path()) else { return Task::none() };
    let s = &app.video.state;
    if !s.loaded || s.duration <= 0.0 || !app.settings.resume_playback {
        return Task::none();
    }
    let (pos, dur) = (s.position, s.duration);
    app.video.last_save = Instant::now();
    Task::perform(
        jobs::blocking(move || {
            let _ = lib.save_position(&path, pos, dur);
        }),
        |_| Message::Noop,
    )
}

pub fn media_key(app: &mut App, key: MediaKey) -> Task<Message> {
    let msg = match key {
        MediaKey::Play | MediaKey::Pause | MediaKey::Toggle => {
            if let Some(p) = &app.video.player {
                match key {
                    MediaKey::Play => p.set_paused(false),
                    MediaKey::Pause => p.set_paused(true),
                    _ => p.toggle_pause(),
                }
            }
            return Task::none();
        }
        MediaKey::Next => Msg::Next,
        MediaKey::Previous => Msg::Previous,
        MediaKey::Stop => Msg::Stop,
        MediaKey::SeekBy(s) => Msg::SeekRelative(s),
        MediaKey::SetPosition(s) => {
            if let Some(p) = &app.video.player {
                p.seek_absolute(s);
            }
            return Task::none();
        }
        MediaKey::Raise => {
            return app.main.map(|id| Task::batch([window::minimize(id, false), window::gain_focus(id)])).unwrap_or_else(Task::none);
        }
    };
    update(app, msg)
}

pub fn subscription(app: &App) -> Subscription<Message> {
    let v = &app.video;
    // Tant que les contrôles sont visibles pendant la lecture, on vérifie
    // régulièrement s'il faut les masquer.
    if v.player.is_some() && v.playing() && (app.tabs.player_active() || app.pip.is_some()) {
        time::every(Duration::from_millis(250)).map(|_| Message::Video(Msg::Tick))
    } else {
        Subscription::none()
    }
}

fn speed_step(current: f64, delta: i32) -> f64 {
    let i = SPEEDS.iter().position(|s| (s - current).abs() < 0.01).unwrap_or(3) as i32;
    SPEEDS[(i + delta).clamp(0, SPEEDS.len() as i32 - 1) as usize]
}

fn cycle_track(state: &PlaybackState, kind: TrackKind, allow_none: bool) -> Option<Option<i64>> {
    let tracks: Vec<i64> = state.tracks.iter().filter(|t| t.kind == kind).map(|t| t.id).collect();
    if tracks.is_empty() {
        return None;
    }
    let current = state.tracks.iter().find(|t| t.kind == kind && t.selected).map(|t| t.id);
    let mut options: Vec<Option<i64>> = tracks.into_iter().map(Some).collect();
    if allow_none {
        options.push(None);
    }
    let i = options.iter().position(|o| *o == current).map(|i| (i + 1) % options.len()).unwrap_or(0);
    Some(options[i])
}

fn request_preview(app: &mut App, seconds: f64) {
    let Some(path) = app.video.current_path() else { return };
    let bucket = (seconds / 2.0).floor() as u64;
    if app.video.previews.contains_key(&bucket) {
        return;
    }
    if app.video.preview_thumbnailer.is_none() {
        match Thumbnailer::new(|r| crate::bus::send(Message::Video(Msg::Preview(Arc::new(r))))) {
            Ok(t) => app.video.preview_thumbnailer = Some(t),
            Err(e) => {
                log::info!("aperçus indisponibles : {e}");
                return;
            }
        }
    }
    app.video.preview_tag = bucket;
    if let Some(t) = &app.video.preview_thumbnailer {
        t.request(ThumbRequest { path, at: SeekAt::Seconds(bucket as f64 * 2.0), max_width: PREVIEW_W, max_height: PREVIEW_H, tag: bucket });
    }
}

pub fn update(app: &mut App, msg: Msg) -> Task<Message> {
    match msg {
        Msg::Updated => {
            app.video.updated.store(false, Ordering::Release);
            let Some(player) = &app.video.player else { return Task::none() };
            if let Some(size) = app.video.target.lock().take() {
                player.set_target_size(size.0, size.1);
            }
            let state = player.state();
            let frame = player.latest_frame();
            let v = &mut app.video;
            let was_loaded = v.state.loaded;
            v.state = state;
            if frame.is_some() {
                v.frame = frame;
            }
            let mut tasks = Vec::new();
            if !was_loaded && v.state.loaded {
                if let (Some(path), true) = (v.current_path(), v.state.duration > 0.0) {
                    let (w, h) = v.state.video_size;
                    tasks.push(Task::done(Message::MediaInfo(path, (w > 0).then_some(w), (h > 0).then_some(h), Some(v.state.duration))));
                }
            }
            // SMTC : titre et état de lecture.
            let title = app.video.title();
            let (playing, pos, dur) = (app.video.playing(), app.video.state.position, app.video.state.duration);
            if let Some(mc) = &mut app.media_controls {
                if app.video.state.loaded {
                    mc.update(&title, playing, pos, dur);
                }
            }
            // Fin de fichier : vidéo suivante si demandé.
            let eof = app.video.state.eof;
            if eof && !app.video.last_eof {
                app.video.last_eof = true;
                tasks.push(save_position(app));
                if app.settings.autoplay_next && app.video.index + 1 < app.video.queue.len() {
                    tasks.push(update(app, Msg::Next));
                }
            } else if !eof {
                app.video.last_eof = false;
            }
            Task::batch(tasks)
        }
        Msg::Load(path, start) => {
            let Some(player) = &app.video.player else { return Task::none() };
            if app.video.current_path().as_ref() != Some(&path) {
                return Task::none();
            }
            player.load(&path, start);
            player.set_paused(false);
            app.video.poke();
            if start.is_some_and(|s| s > 5.0) {
                return app.toast(format!("Reprise à {}", timefmt::duration(start.unwrap_or(0.0))));
            }
            Task::none()
        }
        Msg::TogglePause => {
            if let Some(p) = &app.video.player {
                if app.video.state.eof {
                    p.seek_absolute(0.0);
                    p.set_paused(false);
                } else {
                    p.toggle_pause();
                }
            }
            app.video.poke();
            save_position(app)
        }
        Msg::SeekRelative(s) => {
            if let Some(p) = &app.video.player {
                p.seek_relative(s);
            }
            app.video.poke();
            Task::none()
        }
        Msg::SeekFraction(f) => {
            let d = app.video.duration();
            if let Some(p) = &app.video.player {
                p.seek_absolute(d * f as f64);
            }
            app.video.poke();
            Task::none()
        }
        Msg::SeekDrag(f) => {
            app.video.seeking = Some(f);
            let d = app.video.duration();
            if let Some(p) = &app.video.player {
                // Pendant le glisser : images clés (rapide) ; au relâchement : exact.
                p.seek_keyframe(d * f as f64);
            }
            request_preview(app, d * f as f64);
            Task::none()
        }
        Msg::SeekRelease(f) => {
            app.video.seeking = None;
            let d = app.video.duration();
            if let Some(p) = &app.video.player {
                p.seek_absolute(d * f as f64);
            }
            app.video.poke();
            Task::none()
        }
        Msg::SeekHover(h) => {
            app.video.hover = h;
            app.video.poke();
            if let Some(h) = h {
                let d = app.video.duration();
                if d > 0.0 {
                    request_preview(app, d * h.fraction as f64);
                }
            }
            Task::none()
        }
        Msg::Preview(result) => {
            if app.video.current_path().as_deref() == Some(result.path.as_path()) {
                let img = &result.image;
                let key = media_canvas::next_id();
                app.video.previews.insert(result.tag, (img.width(), img.height(), Arc::new(img.as_raw().clone()), key));
                if app.video.previews.len() > 400 {
                    app.video.previews.clear();
                }
            }
            Task::none()
        }
        Msg::Volume(vol) => {
            let vol = vol.clamp(0.0, 150.0);
            app.settings.volume = vol;
            if let Some(p) = &app.video.player {
                p.set_volume(vol);
                if app.video.state.muted && vol > 0.0 {
                    p.set_muted(false);
                    app.settings.muted = false;
                }
            }
            app.video.poke();
            Task::none()
        }
        Msg::VolumeDelta(d) => {
            let base = if app.video.state.loaded { app.video.state.volume } else { app.settings.volume };
            let t = update(app, Msg::Volume(base + d));
            let vol = app.settings.volume.round();
            Task::batch([t, app.toast(format!("Volume {vol} %"))])
        }
        Msg::ToggleMute => {
            let muted = !app.video.state.muted;
            app.settings.muted = muted;
            if let Some(p) = &app.video.player {
                p.set_muted(muted);
            }
            app.video.poke();
            Task::none()
        }
        Msg::VolumeHover(h) => {
            app.video.volume_hover = h;
            Task::none()
        }
        Msg::FrameStep | Msg::FrameBack => {
            if let Some(p) = &app.video.player {
                if matches!(msg, Msg::FrameStep) {
                    p.frame_step();
                } else {
                    p.frame_back_step();
                }
            }
            app.video.poke();
            Task::none()
        }
        Msg::Speed(s) => {
            if let Some(p) = &app.video.player {
                p.set_speed(s);
            }
            app.video.poke();
            if (s - 1.0).abs() < 0.001 {
                app.toast("Vitesse normale")
            } else {
                app.toast(format!("Vitesse ×{}", format_speed(s)))
            }
        }
        Msg::SpeedStep(d) => {
            let s = speed_step(if app.video.state.speed > 0.0 { app.video.state.speed } else { 1.0 }, d);
            update(app, Msg::Speed(s))
        }
        Msg::CycleAbLoop => {
            let Some(p) = &app.video.player else { return Task::none() };
            p.cycle_ab_loop();
            let text = match (app.video.state.ab_a, app.video.state.ab_b) {
                (None, _) => "Boucle : point A placé",
                (Some(_), None) => "Boucle A-B active",
                _ => "Boucle A-B désactivée",
            };
            app.toast(text)
        }
        Msg::ClearAbLoop => {
            if let Some(p) = &app.video.player {
                p.clear_ab_loop();
            }
            Task::none()
        }
        Msg::ToggleLoop => {
            let on = !app.video.state.loop_file;
            if let Some(p) = &app.video.player {
                p.set_loop_file(on);
            }
            app.toast(if on { "Répétition activée" } else { "Répétition désactivée" })
        }
        Msg::CycleSubtitles => match cycle_track(&app.video.state, TrackKind::Sub, true) {
            Some(id) => update(app, Msg::SubTrack(id)),
            None => app.toast("Aucun sous-titre — ajoutez un fichier depuis le menu ⚙"),
        },
        Msg::CycleAudio => match cycle_track(&app.video.state, TrackKind::Audio, false) {
            Some(id) => update(app, Msg::AudioTrack(id)),
            None => Task::none(),
        },
        Msg::SubTrack(id) => {
            if let Some(p) = &app.video.player {
                p.set_sub_track(id);
            }
            let label = id
                .and_then(|id| app.video.state.tracks.iter().find(|t| t.kind == TrackKind::Sub && t.id == id))
                .map(|t| format!("Sous-titres : {}", t.label()))
                .unwrap_or_else(|| "Sous-titres désactivés".into());
            app.toast(label)
        }
        Msg::AudioTrack(id) => {
            if let Some(p) = &app.video.player {
                p.set_audio_track(id);
            }
            let label = id
                .and_then(|id| app.video.state.tracks.iter().find(|t| t.kind == TrackKind::Audio && t.id == id))
                .map(|t| format!("Audio : {}", t.label()))
                .unwrap_or_else(|| "Audio désactivé".into());
            app.toast(label)
        }
        Msg::PickSubtitle => Task::perform(jobs::pick_subtitle(), |p| Message::Video(Msg::SubtitlePicked(p))),
        Msg::SubtitlePicked(None) => Task::none(),
        Msg::SubtitlePicked(Some(path)) => match &app.video.player {
            Some(p) if app.video.state.loaded => match p.add_subtitle(&path) {
                Ok(()) => app.toast("Sous-titres ajoutés."),
                Err(e) => app.toast(format!("Sous-titres illisibles : {e}")),
            },
            _ => app.toast("Ouvrez d'abord une vidéo."),
        },
        Msg::Chapter(i) => {
            if let Some(p) = &app.video.player {
                p.set_chapter(i);
            }
            app.video.poke();
            Task::none()
        }
        Msg::Screenshot => {
            let Some(p) = &app.video.player else { return Task::none() };
            let dir = app.settings.screenshot_dir();
            let _ = std::fs::create_dir_all(&dir);
            let stem = app.video.current_path().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_else(|| "capture".into());
            let t = app.video.state.position;
            let name = format!("{stem} {:02}-{:02}-{:02}.png", (t / 3600.0) as u32, ((t / 60.0) as u32) % 60, (t as u32) % 60);
            let path = dir.join(name);
            match p.screenshot(&path) {
                Ok(()) => {
                    let n = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    app.toast(format!("Capture enregistrée : {n}"))
                }
                Err(e) => app.toast(format!("Capture impossible : {e}")),
            }
        }
        Msg::TogglePip => {
            if let Some(id) = app.pip.take() {
                return window::close(id);
            }
            if app.video.player.is_none() {
                return Task::none();
            }
            let (w, h) = (480.0, 270.0);
            let (id, open) = window::open(window::Settings {
                size: Size::new(w, h),
                min_size: Some(Size::new(320.0, 180.0)),
                decorations: false,
                level: window::Level::AlwaysOnTop,
                position: window::Position::Default,
                resizable: true,
                exit_on_close_request: false,
                ..Default::default()
            });
            app.pip = Some(id);
            open.map(|id| Message::Video(Msg::PipOpened(id)))
        }
        Msg::PipOpened(id) => window::get_raw_id::<Message>(id).map(|raw| Message::Video(Msg::PipRaw(raw))),
        Msg::PipRaw(raw) => {
            crate::platform::init_pip_window(raw);
            Task::none()
        }
        Msg::PipClosed(id) => {
            if app.pip == Some(id) {
                app.pip = None;
                return window::close(id);
            }
            Task::none()
        }
        Msg::PipHover(h) => {
            app.video.pip_hover = h;
            Task::none()
        }
        Msg::Next | Msg::Previous => {
            let n = app.video.queue.len();
            if n == 0 {
                return Task::none();
            }
            // « Précédent » après 3 s revient au début, comme les lecteurs habituels.
            if matches!(msg, Msg::Previous) && app.video.state.position > 3.0 {
                if let Some(p) = &app.video.player {
                    p.seek_absolute(0.0);
                }
                return Task::none();
            }
            let next = if matches!(msg, Msg::Next) { app.video.index + 1 } else { app.video.index.wrapping_sub(1) };
            if next >= n {
                return Task::none();
            }
            let save = save_position(app);
            app.video.index = next;
            Task::batch([save, play_current(app)])
        }
        Msg::PlayIndex(i) => {
            if i >= app.video.queue.len() {
                return Task::none();
            }
            let save = save_position(app);
            app.video.index = i;
            Task::batch([save, play_current(app)])
        }
        Msg::Enqueue => Task::perform(jobs::pick_files(Some(MediaKind::Video)), |p| Message::Video(Msg::Enqueued(p))),
        Msg::Enqueued(paths) => {
            let empty = app.video.queue.is_empty();
            app.video.queue.extend(paths);
            app.video.queue_open = true;
            if empty {
                return play_current(app);
            }
            Task::none()
        }
        Msg::RemoveFromQueue(i) => {
            if i >= app.video.queue.len() || i == app.video.index {
                return Task::none();
            }
            app.video.queue.remove(i);
            if i < app.video.index {
                app.video.index -= 1;
            }
            Task::none()
        }
        Msg::ToggleInfo => {
            app.video.info_open = !app.video.info_open;
            app.video.queue_open = false;
            Task::none()
        }
        Msg::ToggleQueue => {
            app.video.queue_open = !app.video.queue_open;
            app.video.info_open = false;
            Task::none()
        }
        Msg::ToggleMenu => {
            app.video.menu_open = !app.video.menu_open;
            app.video.poke();
            Task::none()
        }
        Msg::ClosePanels => {
            app.video.menu_open = false;
            app.video.info_open = false;
            app.video.queue_open = false;
            Task::none()
        }
        Msg::BarHover(h) => {
            app.video.bar_hover = h;
            app.video.poke();
            Task::none()
        }
        Msg::Canvas(e) => match e {
            CanvasEvent::Moved => {
                app.video.poke();
                Task::none()
            }
            CanvasEvent::Click => {
                if app.video.menu_open {
                    app.video.menu_open = false;
                    return Task::none();
                }
                update(app, Msg::TogglePause)
            }
            CanvasEvent::DoubleClick => {
                // Le premier clic a basculé la lecture : on l'annule.
                let t = update(app, Msg::TogglePause);
                Task::batch([t, Task::done(Message::ToggleFullscreen)])
            }
            CanvasEvent::Wheel { steps, .. } => update(app, Msg::VolumeDelta((steps * 5.0) as f64)),
            _ => Task::none(),
        },
        Msg::PipCanvas(e) => match e {
            CanvasEvent::Drag { .. } if !app.video.pip_dragging => {
                app.video.pip_dragging = true;
                app.pip.map(window::drag).unwrap_or_else(Task::none)
            }
            CanvasEvent::DragEnd { .. } => {
                app.video.pip_dragging = false;
                Task::none()
            }
            CanvasEvent::Click => {
                app.video.pip_dragging = false;
                update(app, Msg::TogglePause)
            }
            CanvasEvent::DoubleClick => {
                // Retour à la fenêtre principale.
                let close = app.pip.take().map(window::close).unwrap_or_else(Task::none);
                let focus = app.main.map(window::gain_focus).unwrap_or_else(Task::none);
                Task::batch([close, focus])
            }
            CanvasEvent::Moved => {
                app.video.pip_hover = true;
                app.video.poke();
                Task::none()
            }
            _ => Task::none(),
        },
        Msg::Tick | Msg::Frame => {
            if let (Some(p), Some(size)) = (&app.video.player, app.video.target.lock().take()) {
                p.set_target_size(size.0, size.1);
            }
            Task::none()
        }
        Msg::Heartbeat => {
            // Sauvegarde périodique de la position (toutes les 5 s en lecture).
            if app.video.playing() && app.video.last_save.elapsed() > Duration::from_secs(5) {
                return save_position(app);
            }
            Task::none()
        }
        Msg::Stop => {
            let save = save_position(app);
            if let Some(p) = &app.video.player {
                p.stop();
            }
            if let Some(mc) = &mut app.media_controls {
                mc.stop();
            }
            app.video.state = PlaybackState::default();
            app.video.frame = None;
            let pip = app.pip.take().map(window::close).unwrap_or_else(Task::none);
            Task::batch([save, pip, Task::done(Message::RefreshRecents)])
        }
        Msg::Shutdown => {
            let save = save_position(app);
            app.video.player = None;
            app.video.preview_thumbnailer = None;
            save
        }
    }
}

fn format_speed(s: f64) -> String {
    let t = format!("{s:.2}");
    t.trim_end_matches('0').trim_end_matches('.').replace('.', ",")
}

// ---- Vue -------------------------------------------------------------------------

fn video_canvas<'a>(app: &'a App, id: u64, radii: [f32; 4], pip: bool) -> El<'a> {
    let v = &app.video;
    let source = match &v.frame {
        Some(f) => Source::Video(f.clone()),
        None => Source::None,
    };
    let (vw, vh) = v.state.video_size;
    let view = View {
        zoom: Zoom::Fit,
        radii,
        background: Color::BLACK,
        allow_upscale: true,
        aspect_hint: (vw > 0 && vh > 0).then(|| vw as f32 / vh as f32),
        checkerboard: false,
        scale_factor: app.scale_factor,
        ..View::default()
    };
    let target = v.target.clone();
    let mut canvas = MediaCanvas::new(id, source, view);
    canvas = if pip {
        canvas.on_event(|e| Message::Video(Msg::PipCanvas(e)))
    } else {
        canvas.on_event(|e| Message::Video(Msg::Canvas(e)))
    };
    // Seule la vue principale fixe la résolution de rendu de mpv.
    if !pip || app.main.is_none() || !app.tabs.player_active() {
        canvas = canvas.on_render_size(Arc::new(move |w, h| {
            let mut t = target.lock();
            *t = Some((w, h));
        }));
    }
    shader(canvas).width(Length::Fill).height(Length::Fill).into()
}

fn time_label<'a>(v: &VideoScreen) -> El<'a> {
    let p = palette();
    let pos = v.seeking.map(|f| f as f64 * v.duration()).unwrap_or(v.state.position);
    row![
        text(timefmt::duration(pos)).size(size::compact()).color(p.text),
        text("/").size(size::compact()).color(p.muted),
        text(timefmt::duration(v.duration())).size(size::compact()).color(p.text),
    ]
    .spacing(6)
    .into()
}

fn bar_icon<'a>(ic: Icon, tip: &'a str, msg: Message, active: bool) -> El<'a> {
    let p = palette();
    ui::icon_button_colored(ic, tip, Some(msg), if active { p.accent } else { p.text }, 18.0)
}

fn seek<'a>(v: &VideoScreen) -> El<'a> {
    let d = v.duration();
    let fraction = |t: f64| if d > 0.0 { (t / d) as f32 } else { 0.0 };
    let value = v.seeking.unwrap_or_else(|| fraction(v.state.position));
    seek_bar(value)
        .chapters(v.state.chapters.iter().map(|c| fraction(c.time)).collect())
        .ab_loop(v.state.ab_a.map(fraction), v.state.ab_b.map(fraction))
        .on_hover(|h| Message::Video(Msg::SeekHover(h)))
        .on_seek(|f| Message::Video(Msg::SeekDrag(f)))
        .on_release(|f| Message::Video(Msg::SeekRelease(f)))
        .into()
}

/// Barre de contrôle flottante (932 × 96 sur la maquette).
fn control_bar<'a>(app: &'a App, fullscreen_style: bool, pip: bool) -> El<'a> {
    let v = &app.video;
    let play_icon = if v.playing() { Icon::Pause } else { Icon::Play };
    let left = row![
        bar_icon(Icon::SkipBack, "Précédent (Maj+N)", Message::Video(Msg::Previous), false),
        bar_icon(play_icon, if v.playing() { "Pause (Espace)" } else { "Lecture (Espace)" }, Message::Video(Msg::TogglePause), false),
        bar_icon(Icon::SkipForward, "Suivant (N)", Message::Video(Msg::Next), false),
        ui::hspace(6.0),
        time_label(v),
    ]
    .spacing(0)
    .align_y(Alignment::Center);

    let volume_icon = if v.state.muted || v.state.volume <= 0.0 { Icon::VolumeX } else { Icon::Volume };
    let mut volume = row![].align_y(Alignment::Center).spacing(4);
    if v.volume_hover && !pip {
        volume = volume.push(
            container(slider(0.0..=150.0, if v.state.loaded { v.state.volume } else { app.settings.volume }, |x| Message::Video(Msg::Volume(x))).step(1.0).style(style::slider))
                .width(96),
        );
    }
    volume = volume.push(bar_icon(volume_icon, "Couper le son (M)", Message::Video(Msg::ToggleMute), false));
    let volume = mouse_area(volume).on_enter(Message::Video(Msg::VolumeHover(true))).on_exit(Message::Video(Msg::VolumeHover(false)));

    let mut right = row![volume].spacing(0).align_y(Alignment::Center);
    if !pip {
        right = right.push(bar_icon(Icon::Gear, "Réglages de lecture", Message::Video(Msg::ToggleMenu), v.menu_open));
    }
    right = right.push(bar_icon(Icon::Pip, "Picture-in-Picture (P)", Message::Video(Msg::TogglePip), app.pip.is_some()));
    if !pip {
        right = right.push(bar_icon(Icon::Fullscreen, "Plein écran (F)", Message::ToggleFullscreen, fullscreen_style));
    }

    let bar = column![
        container(seek(v)).padding(Padding { left: 16.0, right: 16.0, top: 0.0, bottom: 0.0 }),
        row![left, horizontal_space(), right].align_y(Alignment::Center).padding(Padding { left: 8.0, right: 12.0, top: 0.0, bottom: 0.0 }),
    ]
    .spacing(if pip { 6 } else { 10 });
    let c = container(bar)
        .padding(Padding { top: if pip { 10.0 } else { 9.0 }, bottom: if pip { 8.0 } else { 10.0 }, ..Padding::ZERO })
        .width(Length::Fill)
        .style(style::overlay_bar);
    mouse_area(c).on_enter(Message::Video(Msg::BarHover(true))).on_exit(Message::Video(Msg::BarHover(false))).into()
}

/// Aperçu au survol de la barre : 182 × 132, image 172 × 94, temps dessous.
fn hover_preview<'a>(app: &'a App, bar_left: f32) -> Option<El<'a>> {
    let v = &app.video;
    let h = v.hover?;
    let d = v.duration();
    if d <= 0.0 {
        return None;
    }
    let p = palette();
    let seconds = d * h.fraction as f64;
    let bucket = (seconds / 2.0).floor() as u64;
    let image: El = match v.previews.get(&bucket).or_else(|| v.previews.get(&v.preview_tag)) {
        Some((w, ht, px, key)) => {
            let view = View { zoom: Zoom::Fill, radii: [8.0; 4], background: Color::BLACK, allow_upscale: true, checkerboard: false, ..View::default() };
            shader(MediaCanvas::<Message>::new(0x4B49_0003, Source::Image { key: *key, width: *w, height: *ht, pixels: px.clone() }, view))
                .width(172)
                .height(94)
                .into()
        }
        None => container(Space::new(172, 94)).style(style::card).into(),
    };
    let card = container(
        column![image, text(timefmt::duration(seconds)).size(size::compact()).font(theme::semibold()).color(p.text)]
            .spacing(9)
            .align_x(Alignment::Center),
    )
    .padding(Padding { top: 5.0, right: 5.0, bottom: 9.0, left: 5.0 })
    .width(182)
    .style(|_| container::Style {
        background: Some(palette().background.into()),
        border: iced::Border { radius: 12.0.into(), ..Default::default() },
        shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.35), offset: iced::Vector::new(0.0, 6.0), blur_radius: 18.0 },
        ..Default::default()
    });
    let x = (bar_left + 16.0 + h.x - 91.0).max(0.0);
    Some(container(card).padding(Padding { left: x, ..Padding::ZERO }).into())
}

/// Menu ⚙ : vitesse, pistes, chapitres, boucles, capture.
fn settings_menu<'a>(app: &'a App) -> El<'a> {
    let v = &app.video;
    let section = |t: &'a str| -> El<'a> { container(ui::overline(t)).padding(Padding { top: 6.0, bottom: 2.0, left: 4.0, right: 0.0 }).into() };
    let item = |label: String, selected: bool, msg: Message| -> El<'a> {
        button(
            row![
                text(label).size(size::compact()).width(Length::Fill),
                if selected { icon(Icon::Check, 14.0, palette().accent).into() } else { El::from(Space::new(14, 14)) },
            ]
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([6, 8])
        .style(style::menu_item(selected))
        .on_press(msg)
        .into()
    };
    let mut col = column![].spacing(2);

    col = col.push(section("Vitesse"));
    let mut speeds = row![].spacing(4);
    for s in SPEEDS {
        let selected = (v.state.speed - s).abs() < 0.01 || (v.state.speed == 0.0 && s == 1.0);
        speeds = speeds.push(
            button(text(format_speed(s)).size(size::caption()).font(theme::semibold()))
                .padding([4, 6])
                .style(style::segment(selected))
                .on_press(Message::Video(Msg::Speed(s))),
        );
    }
    col = col.push(scrollable(speeds).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(3).scroller_width(3))).style(style::scroll));

    col = col.push(section("Sous-titres"));
    let subs: Vec<_> = v.state.tracks.iter().filter(|t| t.kind == TrackKind::Sub).collect();
    col = col.push(item("Désactivés".into(), !subs.iter().any(|t| t.selected), Message::Video(Msg::SubTrack(None))));
    for t in subs {
        col = col.push(item(t.label(), t.selected, Message::Video(Msg::SubTrack(Some(t.id)))));
    }
    col = col.push(item("Ajouter un fichier…".into(), false, Message::Video(Msg::PickSubtitle)));

    let audio: Vec<_> = v.state.tracks.iter().filter(|t| t.kind == TrackKind::Audio).collect();
    if audio.len() > 1 {
        col = col.push(section("Audio"));
        for t in audio {
            col = col.push(item(t.label(), t.selected, Message::Video(Msg::AudioTrack(Some(t.id)))));
        }
    }

    if !v.state.chapters.is_empty() {
        col = col.push(section("Chapitres"));
        for (i, c) in v.state.chapters.iter().enumerate() {
            let title = if c.title.is_empty() { format!("Chapitre {}", i + 1) } else { c.title.clone() };
            col = col.push(item(format!("{} · {}", timefmt::duration(c.time), title), v.state.chapter == Some(i as i64), Message::Video(Msg::Chapter(i as i64))));
        }
    }

    col = col.push(section("Outils"));
    let ab = match (v.state.ab_a, v.state.ab_b) {
        (None, _) => "Boucle A-B : placer A".to_string(),
        (Some(a), None) => format!("Boucle A-B : placer B (A = {})", timefmt::duration(a)),
        (Some(a), Some(b)) => format!("Boucle {} → {} (retirer)", timefmt::duration(a), timefmt::duration(b)),
    };
    col = col.push(item(ab, v.state.ab_b.is_some(), Message::Video(if v.state.ab_b.is_some() { Msg::ClearAbLoop } else { Msg::CycleAbLoop })));
    col = col.push(item("Répéter la vidéo".into(), v.state.loop_file, Message::Video(Msg::ToggleLoop)));
    col = col.push(item("Image précédente  ,".into(), false, Message::Video(Msg::FrameBack)));
    col = col.push(item("Image suivante  .".into(), false, Message::Video(Msg::FrameStep)));
    col = col.push(item("Capture d'écran  S".into(), false, Message::Video(Msg::Screenshot)));

    container(scrollable(col.padding(Padding { right: 8.0, ..Padding::ZERO })).style(style::scroll))
        .width(280)
        .max_height(420)
        .padding(8)
        .style(style::popover)
        .into()
}

pub fn view(app: &App) -> El<'_> {
    if app.fullscreen {
        return fullscreen_view(app);
    }
    let v = &app.video;
    let p = palette();
    let path = v.current_path();
    let mut crumbs = vec!["Vidéos".to_string()];
    if let Some(parent) = path.as_ref().and_then(|p| p.parent()).and_then(|p| p.file_name()) {
        crumbs.push(parent.to_string_lossy().into_owned());
    }
    crumbs.push(v.tab_title());
    let actions = row![
        ui::icon_button_colored(Icon::ListVideo, "File d'attente", Some(Message::Video(Msg::ToggleQueue)), if v.queue_open { p.accent } else { p.text }, 18.0),
        ui::hspace(6.0),
        ui::secondary_button(Some(Icon::Info), "Informations", Some(Message::Video(Msg::ToggleInfo))),
    ]
    .align_y(Alignment::Center);
    let header = ui::page_header(v.title(), Some(ui::breadcrumb(crumbs)), Some(actions.into()));

    let r = style::r_lg();
    let mut layers = stack![video_canvas(app, v.canvas, [r; 4], false)];
    if let Some(err) = &v.player_error {
        layers = layers.push(
            container(
                column![icon(Icon::Film, 30.0, p.accent), ui::heading("Lecture impossible"), ui::muted(err.clone()).width(460).center()]
                    .spacing(10)
                    .align_x(Alignment::Center),
            )
            .center(Length::Fill),
        );
    } else if !v.state.loaded && v.current_path().is_some() {
        layers = layers.push(container(ui::muted("Chargement…")).center(Length::Fill));
    } else if v.current_path().is_none() {
        layers = layers.push(
            container(
                column![
                    icon(Icon::Film, 30.0, p.accent),
                    ui::heading("Aucune vidéo"),
                    ui::primary_button(Some(Icon::FolderOpen), "Ouvrir une vidéo", Message::OpenDialog(Some(MediaKind::Video))),
                ]
                .spacing(12)
                .align_x(Alignment::Center),
            )
            .center(Length::Fill),
        );
    }
    if v.controls_visible() && v.player_error.is_none() && v.current_path().is_some() {
        // Barre : 932 px sur une zone de 1028 → marges de 48 px, 24 px du bas.
        let mut bottom = column![].spacing(14);
        if let Some(preview) = hover_preview(app, 48.0) {
            bottom = bottom.push(preview);
        }
        bottom = bottom.push(control_bar(app, false, false));
        let mut overlay = stack![container(bottom).padding(Padding { left: 48.0, right: 48.0, bottom: 24.0, top: 0.0 }).align_bottom(Length::Fill).width(Length::Fill)];
        if v.menu_open {
            overlay = overlay.push(
                container(settings_menu(app))
                    .align_right(Length::Fill)
                    .align_bottom(Length::Fill)
                    .padding(Padding { right: 60.0, bottom: 132.0, ..Padding::ZERO }),
            );
        }
        layers = layers.push(overlay);
    }

    let mut main = row![container(layers).width(Length::Fill).height(Length::Fill)].spacing(16);
    if v.info_open {
        main = main.push(info_panel(app));
    } else if v.queue_open {
        main = main.push(queue_panel(app));
    }
    container(column![header, ui::vspace(18.0), main.height(Length::Fill), ui::vspace(28.0)])
        .padding(page_padding())
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Plein écran (maquette 06B) : vidéo bord à bord, titre en haut à gauche,
/// barre de 988 px centrée à 44 px du bas.
fn fullscreen_view(app: &App) -> El<'_> {
    let v = &app.video;
    let p = palette();
    let mut layers = stack![video_canvas(app, v.canvas, [0.0; 4], false)];
    if v.controls_visible() && v.current_path().is_some() {
        let card = container(
            column![
                text(v.title()).size(size::body()).font(theme::semibold()).color(p.text),
                text("Plein écran · Échap pour quitter").size(size::caption()).color(p.muted),
            ]
            .spacing(6),
        )
        .padding(Padding { top: 12.0, right: 40.0, bottom: 12.0, left: 14.0 })
        .style(style::overlay_bar);
        let width = (app.window_size.width - 292.0).clamp(480.0, 988.0);
        let left = (app.window_size.width - width) / 2.0;
        let mut bottom = column![].spacing(14).width(Length::Fill);
        if let Some(preview) = hover_preview(app, left) {
            bottom = bottom.push(preview);
        }
        bottom = bottom.push(container(container(control_bar(app, true, false)).width(width)).center_x(Length::Fill));
        layers = layers.push(container(card).padding(Padding { top: 28.0, left: 36.0, ..Padding::ZERO }));
        layers = layers.push(container(bottom).padding(Padding { bottom: 44.0, ..Padding::ZERO }).align_bottom(Length::Fill));
        if v.menu_open {
            layers = layers.push(
                container(settings_menu(app))
                    .align_right(Length::Fill)
                    .align_bottom(Length::Fill)
                    .padding(Padding { right: left + 40.0, bottom: 156.0, ..Padding::ZERO }),
            );
        }
    }
    layers.into()
}

/// Fenêtre Picture-in-Picture (maquette 06A).
pub fn pip_view(app: &App) -> El<'_> {
    let v = &app.video;
    let p = palette();
    let mut layers = stack![video_canvas(app, v.pip_canvas, [12.0; 4], true)];
    if v.pip_hover || !v.playing() || Instant::now() < v.controls_until {
        let close = button(container(icon(Icon::Close, 14.0, p.text)).center(Length::Fill))
            .width(32)
            .height(32)
            .padding(0)
            .style(style::on_media)
            .on_press(Message::Video(Msg::TogglePip));
        let top = row![text(v.title()).size(size::body()).font(theme::semibold()).color(p.text), horizontal_space(), close]
            .align_y(Alignment::Center)
            .padding(Padding { top: 8.0, right: 8.0, bottom: 0.0, left: 14.0 });
        let shade = container(Space::new(Length::Fill, 56)).style(|_| container::Style {
            background: Some(iced::Background::Gradient(
                iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                    .add_stop(0.0, Color::from_rgba(0.0, 0.0, 0.0, 0.55))
                    .add_stop(1.0, Color::from_rgba(0.0, 0.0, 0.0, 0.0))
                    .into(),
            )),
            border: iced::Border { radius: iced::border::Radius { top_left: 12.0, top_right: 12.0, bottom_right: 0.0, bottom_left: 0.0 }, ..Default::default() },
            ..Default::default()
        });
        layers = layers.push(shade);
        layers = layers.push(top);
        layers = layers.push(container(control_bar(app, false, true)).padding(Padding { left: 12.0, right: 12.0, bottom: 12.0, top: 0.0 }).align_bottom(Length::Fill));
    }
    mouse_area(container(layers).width(Length::Fill).height(Length::Fill))
        .on_enter(Message::Video(Msg::PipHover(true)))
        .on_exit(Message::Video(Msg::PipHover(false)))
        .into()
}

fn info_panel(app: &App) -> El<'_> {
    let v = &app.video;
    let p = palette();
    let row_ = |label: &'static str, value: String| -> El<'static> {
        column![ui::caption(label), text(value).size(size::body()).font(theme::semibold()).color(palette().text)].spacing(6).into()
    };
    let sep = || ui::divider();
    let mut col = column![
        row![
            ui::heading("Informations"),
            horizontal_space(),
            ui::icon_button_colored(Icon::Close, "Fermer", Some(Message::Video(Msg::ToggleInfo)), p.muted, 14.0)
        ]
        .align_y(Alignment::Center)
    ]
    .spacing(14);
    if let Some(path) = v.current_path() {
        col = col.push(sep());
        col = col.push(row_("Fichier", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        col = col.push(sep());
        col = col.push(row_("Durée", timefmt::duration(v.duration())));
        let (w, h) = v.state.video_size;
        if w > 0 {
            col = col.push(sep());
            col = col.push(row_("Résolution", format!("{} × {} px", media::group_thousands(w as u64), media::group_thousands(h as u64))));
        }
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        col = col.push(sep());
        let codec = v.state.tracks.iter().find(|t| t.kind == TrackKind::Video && t.selected).and_then(|t| t.codec.clone()).map(|c| c.to_uppercase());
        col = col.push(row_(
            "Format",
            [Some(media::format_name(&path)), codec, Some(media::human_size(size))].into_iter().flatten().collect::<Vec<_>>().join(" · "),
        ));
        col = col.push(sep());
        col = col.push(row_(
            "Décodage",
            match v.state.hwdec.as_deref() {
                Some(h) if !h.is_empty() && h != "no" => format!("Matériel ({h})"),
                _ => "Logiciel".into(),
            },
        ));
        let audio = v.state.tracks.iter().filter(|t| t.kind == TrackKind::Audio).count();
        let subs = v.state.tracks.iter().filter(|t| t.kind == TrackKind::Sub).count();
        col = col.push(sep());
        col = col.push(row_("Pistes", format!("{audio} audio · {subs} sous-titres")));
        if let Some(dir) = path.parent() {
            col = col.push(sep());
            col = col.push(row_("Emplacement", dir.display().to_string()));
        }
    }
    container(scrollable(col).style(style::scroll).height(Length::Fill))
        .width(246)
        .height(Length::Fill)
        .padding(16)
        .style(style::surface)
        .into()
}

fn queue_panel(app: &App) -> El<'_> {
    let v = &app.video;
    let p = palette();
    let mut col = column![
        row![
            ui::heading("File d'attente"),
            horizontal_space(),
            ui::icon_button_colored(Icon::Plus, "Ajouter des vidéos", Some(Message::Video(Msg::Enqueue)), p.text, 16.0),
            ui::icon_button_colored(Icon::Close, "Fermer", Some(Message::Video(Msg::ToggleQueue)), p.muted, 14.0),
        ]
        .align_y(Alignment::Center),
        ui::vspace(6.0),
    ]
    .spacing(4);
    for (i, path) in v.queue.iter().enumerate() {
        let current = i == v.index;
        let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let thumb = ui::thumbnail(ui::thumb_id(path, 4), app.thumbs.get(path, crate::thumbs::SMALL), Length::Fixed(56.0), Length::Fixed(32.0), [6.0; 4]);
        let mut line = row![
            thumb,
            text(name).size(size::compact()).font(if current { theme::semibold() } else { theme::body() }).color(if current { p.accent } else { p.text }).width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if !current {
            line = line.push(ui::icon_button_colored(Icon::Close, "Retirer", Some(Message::Video(Msg::RemoveFromQueue(i))), p.muted, 10.0));
        }
        col = col.push(button(line).width(Length::Fill).padding([6, 6]).style(style::menu_item(current)).on_press(Message::Video(Msg::PlayIndex(i))));
    }
    container(scrollable(col).style(style::scroll).height(Length::Fill))
        .width(246)
        .height(Length::Fill)
        .padding(16)
        .style(style::surface)
        .into()
}
