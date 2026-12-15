//! Lecteur vidéo : une instance mpv, un thread d'événements, un thread de rendu.

use super::mpv::{self, Mpv, SwRenderer};
use super::{fit_render_size, AlignedBuf, SharedFrame, VideoFrame};
use parking_lot::{Condvar, Mutex};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Sub,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: i64,
    pub kind: TrackKind,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub selected: bool,
    pub external: bool,
}

impl Track {
    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        if let Some(t) = &self.title {
            parts.push(t.clone());
        }
        if let Some(l) = &self.lang {
            parts.push(l.to_uppercase());
        }
        if parts.is_empty() {
            parts.push(format!("Piste {}", self.id));
        }
        if let Some(c) = &self.codec {
            parts.push(c.to_uppercase());
        }
        if self.external {
            parts.push("externe".into());
        }
        parts.join(" · ")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub time: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlaybackState {
    pub path: Option<PathBuf>,
    pub title: Option<String>,
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub eof: bool,
    pub loaded: bool,
    pub video_size: (u32, u32),
    pub tracks: Vec<Track>,
    pub chapters: Vec<Chapter>,
    pub chapter: Option<i64>,
    pub ab_a: Option<f64>,
    pub ab_b: Option<f64>,
    pub loop_file: bool,
    pub buffering: bool,
    pub hwdec: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PlayerOptions {
    pub hardware_decoding: bool,
    pub volume: f64,
    pub muted: bool,
    pub subtitle_scale: f64,
}

impl Default for PlayerOptions {
    fn default() -> Self {
        Self { hardware_decoding: true, volume: 100.0, muted: false, subtitle_scale: 1.0 }
    }
}

type Notify = Box<dyn Fn() + Send + Sync>;

struct Shared {
    frame: Mutex<Option<SharedFrame>>,
    target: Mutex<(u32, u32)>,
    state: Mutex<PlaybackState>,
    signal: Mutex<bool>,
    cond: Condvar,
    quit: AtomicBool,
    generation: AtomicU64,
    notify: Notify,
}

impl Shared {
    fn wake_renderer(&self) {
        *self.signal.lock() = true;
        self.cond.notify_one();
    }
}

unsafe extern "C" fn on_render_update(user: *mut c_void) {
    let shared = &*(user as *const Shared);
    shared.wake_renderer();
}

pub struct Player {
    mpv: Arc<Mpv>,
    shared: Arc<Shared>,
    render_thread: Option<JoinHandle<()>>,
    event_thread: Option<JoinHandle<()>>,
}

// Identifiants des propriétés observées.
const P_TIME: u64 = 1;
const P_DURATION: u64 = 2;
const P_PAUSE: u64 = 3;
const P_VOLUME: u64 = 4;
const P_MUTE: u64 = 5;
const P_SPEED: u64 = 6;
const P_EOF: u64 = 7;
const P_DW: u64 = 8;
const P_DH: u64 = 9;
const P_TRACKS: u64 = 10;
const P_CHAPTERS: u64 = 11;
const P_CHAPTER: u64 = 12;
const P_AB_A: u64 = 13;
const P_AB_B: u64 = 14;
const P_TITLE: u64 = 15;
const P_BUFFERING: u64 = 16;
const P_HWDEC: u64 = 17;
const P_LOOP: u64 = 18;

impl Player {
    /// Crée le lecteur. `notify` est appelé (depuis un thread de travail) à
    /// chaque nouvelle image ou changement d'état : l'interface s'en sert pour
    /// se redessiner.
    pub fn new(opts: PlayerOptions, notify: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let mpv = Mpv::create()?;
        let set = |k: &str, v: &str| {
            if let Err(e) = mpv.set_option(k, v) {
                log::warn!("option mpv {k}={v} : {e}");
            }
        };
        set("vo", "libmpv");
        set("hwdec", if opts.hardware_decoding { "auto-copy-safe" } else { "no" });
        set("keep-open", "yes");
        set("idle", "yes");
        set("input-default-bindings", "no");
        set("input-vo-keyboard", "no");
        set("osc", "no");
        set("osd-level", "0");
        set("terminal", "no");
        set("audio-client-name", "Kindle");
        set("title", "Kindle");
        set("volume", &format!("{}", opts.volume));
        set("mute", if opts.muted { "yes" } else { "no" });
        set("volume-max", "150");
        set("sub-auto", "fuzzy");
        set("sub-ass", "yes");
        set("sub-scale", &format!("{}", opts.subtitle_scale));
        set("sub-font", "Segoe UI");
        set("sub-border-size", "2.5");
        set("sub-shadow-offset", "1");
        set("audio-file-auto", "fuzzy");
        set("screenshot-format", "png");
        set("hr-seek", "yes");
        set("demuxer-max-bytes", "150MiB");
        set("cache", "auto");
        mpv.initialize()?;
        mpv.request_log_messages("warn");

        let observe = [
            (P_TIME, "time-pos", mpv::MPV_FORMAT_DOUBLE),
            (P_DURATION, "duration", mpv::MPV_FORMAT_DOUBLE),
            (P_PAUSE, "pause", mpv::MPV_FORMAT_FLAG),
            (P_VOLUME, "volume", mpv::MPV_FORMAT_DOUBLE),
            (P_MUTE, "mute", mpv::MPV_FORMAT_FLAG),
            (P_SPEED, "speed", mpv::MPV_FORMAT_DOUBLE),
            (P_EOF, "eof-reached", mpv::MPV_FORMAT_FLAG),
            (P_DW, "dwidth", mpv::MPV_FORMAT_INT64),
            (P_DH, "dheight", mpv::MPV_FORMAT_INT64),
            (P_TRACKS, "track-list/count", mpv::MPV_FORMAT_INT64),
            (P_CHAPTERS, "chapter-list/count", mpv::MPV_FORMAT_INT64),
            (P_CHAPTER, "chapter", mpv::MPV_FORMAT_INT64),
            (P_AB_A, "ab-loop-a", mpv::MPV_FORMAT_DOUBLE),
            (P_AB_B, "ab-loop-b", mpv::MPV_FORMAT_DOUBLE),
            (P_TITLE, "media-title", mpv::MPV_FORMAT_STRING),
            (P_BUFFERING, "paused-for-cache", mpv::MPV_FORMAT_FLAG),
            (P_HWDEC, "hwdec-current", mpv::MPV_FORMAT_STRING),
            (P_LOOP, "loop-file", mpv::MPV_FORMAT_STRING),
        ];
        for (id, name, fmt) in observe {
            let _ = mpv.observe(id, name, fmt);
        }

        let shared = Arc::new(Shared {
            frame: Mutex::new(None),
            target: Mutex::new((1280, 720)),
            state: Mutex::new(PlaybackState {
                volume: opts.volume,
                muted: opts.muted,
                speed: 1.0,
                paused: false,
                ..Default::default()
            }),
            signal: Mutex::new(false),
            cond: Condvar::new(),
            quit: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            notify: Box::new(notify),
        });
        let mpv = Arc::new(mpv);

        // Le contexte de rendu est créé ici puis confié au thread de rendu,
        // qui le libère avant de rendre la main (avant mpv_terminate_destroy).
        let renderer = unsafe {
            SwRenderer::new(&mpv, on_render_update, Arc::as_ptr(&shared) as *mut c_void)?
        };

        let render_thread = {
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("kindle-video-render".into())
                .spawn(move || render_loop(renderer, shared))
                .map_err(|e| e.to_string())?
        };
        let event_thread = {
            let shared = shared.clone();
            let mpv = mpv.clone();
            std::thread::Builder::new()
                .name("kindle-video-events".into())
                .spawn(move || event_loop(mpv, shared))
                .map_err(|e| e.to_string())?
        };

        Ok(Self { mpv, shared, render_thread: Some(render_thread), event_thread: Some(event_thread) })
    }

    pub fn is_available() -> bool {
        mpv::is_available()
    }

    // ---- Chargement -------------------------------------------------------

    /// Ouvre un fichier, éventuellement à une position de reprise.
    pub fn load(&self, path: &Path, start: Option<f64>) {
        {
            let mut st = self.shared.state.lock();
            st.path = Some(path.to_path_buf());
            st.title = path.file_name().map(|n| n.to_string_lossy().into_owned());
            st.position = start.unwrap_or(0.0);
            st.duration = 0.0;
            st.loaded = false;
            st.eof = false;
            st.error = None;
            st.tracks.clear();
            st.chapters.clear();
            st.ab_a = None;
            st.ab_b = None;
        }
        let p = path.to_string_lossy().into_owned();
        let options = match start {
            Some(s) if s > 0.0 => format!("start={s:.3}"),
            _ => String::new(),
        };
        let _ = self.mpv.set_flag("pause", false);
        if let Err(e) = self.mpv.command(&["loadfile", &p, "replace", "-1", &options]) {
            // Anciennes versions : pas d'argument d'index.
            if self.mpv.command(&["loadfile", &p, "replace", &options]).is_err() {
                self.shared.state.lock().error = Some(e);
            }
        }
    }

    pub fn stop(&self) {
        let _ = self.mpv.command(&["stop"]);
        *self.shared.frame.lock() = None;
    }

    // ---- Transport --------------------------------------------------------

    pub fn set_paused(&self, paused: bool) {
        let _ = self.mpv.set_flag("pause", paused);
    }

    pub fn toggle_pause(&self) {
        let st = self.state();
        if st.eof {
            self.seek_absolute(0.0);
            self.set_paused(false);
        } else {
            self.set_paused(!st.paused);
        }
    }

    /// Recherche précise (relâchement de la barre, flèches).
    pub fn seek_absolute(&self, seconds: f64) {
        let _ = self.mpv.command_async(&["seek", &format!("{seconds:.3}"), "absolute+exact"]);
        self.shared.state.lock().position = seconds;
    }

    /// Recherche rapide sur image clé (pendant un glissement).
    pub fn seek_keyframe(&self, seconds: f64) {
        let _ = self.mpv.command_async(&["seek", &format!("{seconds:.3}"), "absolute+keyframes"]);
        self.shared.state.lock().position = seconds;
    }

    pub fn seek_relative(&self, seconds: f64) {
        let _ = self.mpv.command_async(&["seek", &format!("{seconds:.3}"), "relative+exact"]);
    }

    pub fn frame_step(&self) {
        let _ = self.mpv.command(&["frame-step"]);
    }

    pub fn frame_back_step(&self) {
        let _ = self.mpv.command(&["frame-back-step"]);
    }

    pub fn set_speed(&self, speed: f64) {
        let _ = self.mpv.set_f64("speed", speed.clamp(0.25, 4.0));
    }

    pub fn set_volume(&self, volume: f64) {
        let _ = self.mpv.set_f64("volume", volume.clamp(0.0, 150.0));
    }

    pub fn set_muted(&self, muted: bool) {
        let _ = self.mpv.set_flag("mute", muted);
    }

    pub fn set_loop_file(&self, enabled: bool) {
        let _ = self.mpv.set_str("loop-file", if enabled { "inf" } else { "no" });
    }

    // ---- Boucle A-B ---------------------------------------------------------

    /// Cycle A → B → désactivé, comme la touche `l` de mpv.
    pub fn cycle_ab_loop(&self) {
        let st = self.state();
        match (st.ab_a, st.ab_b) {
            (None, _) => {
                let _ = self.mpv.set_f64("ab-loop-a", st.position);
            }
            (Some(a), None) => {
                let b = st.position.max(a + 0.1);
                let _ = self.mpv.set_f64("ab-loop-b", b);
            }
            _ => self.clear_ab_loop(),
        }
    }

    pub fn clear_ab_loop(&self) {
        let _ = self.mpv.set_str("ab-loop-a", "no");
        let _ = self.mpv.set_str("ab-loop-b", "no");
    }

    // ---- Pistes ---------------------------------------------------------------

    pub fn set_audio_track(&self, id: Option<i64>) {
        let v = id.map(|i| i.to_string()).unwrap_or_else(|| "no".into());
        let _ = self.mpv.set_str("aid", &v);
    }

    pub fn set_sub_track(&self, id: Option<i64>) {
        let v = id.map(|i| i.to_string()).unwrap_or_else(|| "no".into());
        let _ = self.mpv.set_str("sid", &v);
    }

    pub fn add_subtitle(&self, path: &Path) -> Result<(), String> {
        self.mpv.command(&["sub-add", &path.to_string_lossy(), "select"])
    }

    pub fn set_subtitle_scale(&self, scale: f64) {
        let _ = self.mpv.set_f64("sub-scale", scale.clamp(0.3, 3.0));
    }

    pub fn set_chapter(&self, index: i64) {
        let _ = self.mpv.set_str("chapter", &index.to_string());
    }

    pub fn set_hardware_decoding(&self, enabled: bool) {
        let _ = self.mpv.set_str("hwdec", if enabled { "auto-copy-safe" } else { "no" });
    }

    // ---- Capture ------------------------------------------------------------------

    /// Capture de l'image vidéo (sans sous-titres) dans `path` (PNG).
    pub fn screenshot(&self, path: &Path) -> Result<(), String> {
        self.mpv.command(&["screenshot-to-file", &path.to_string_lossy(), "video"])
    }

    // ---- Rendu ----------------------------------------------------------------------

    /// Taille (pixels physiques) de la zone d'affichage.
    pub fn set_target_size(&self, width: u32, height: u32) {
        let mut t = self.shared.target.lock();
        if *t != (width, height) {
            *t = (width, height);
            drop(t);
            self.shared.wake_renderer();
        }
    }

    pub fn latest_frame(&self) -> Option<SharedFrame> {
        self.shared.frame.lock().clone()
    }

    pub fn state(&self) -> PlaybackState {
        self.shared.state.lock().clone()
    }

    /// Accès direct à mpv (propriétés avancées).
    pub fn mpv(&self) -> &Mpv {
        &self.mpv
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::SeqCst);
        self.shared.wake_renderer();
        if let Some(t) = self.render_thread.take() {
            let _ = t.join();
        }
        let _ = self.mpv.command(&["quit"]);
        self.mpv.wakeup();
        if let Some(t) = self.event_thread.take() {
            let _ = t.join();
        }
    }
}

fn render_loop(renderer: SwRenderer, shared: Arc<Shared>) {
    loop {
        {
            let mut sig = shared.signal.lock();
            while !*sig && !shared.quit.load(Ordering::SeqCst) {
                shared.cond.wait(&mut sig);
            }
            *sig = false;
        }
        if shared.quit.load(Ordering::SeqCst) {
            break;
        }
        let flags = renderer.update();
        let resized = {
            let frame = shared.frame.lock();
            let target = *shared.target.lock();
            let video = shared.state.lock().video_size;
            frame.as_ref().is_some_and(|f| (f.width, f.height) != fit_render_size(video, target))
        };
        if flags & mpv::MPV_RENDER_UPDATE_FRAME == 0 && !resized {
            continue;
        }
        let video = shared.state.lock().video_size;
        if video.0 == 0 || video.1 == 0 {
            continue;
        }
        let (w, h) = fit_render_size(video, *shared.target.lock());
        let stride = w as usize * 4;
        let mut data = AlignedBuf::new(stride * h as usize);
        if !renderer.render(w, h, stride, &mut data) {
            continue;
        }
        let generation = shared.generation.fetch_add(1, Ordering::Relaxed) + 1;
        *shared.frame.lock() = Some(Arc::new(VideoFrame { width: w, height: h, stride, data, generation }));
        (shared.notify)();
    }
    drop(renderer);
}

fn refresh_tracks(mpv: &Mpv) -> Vec<Track> {
    let count = mpv.get_i64("track-list/count").unwrap_or(0);
    (0..count)
        .filter_map(|i| {
            let p = |k: &str| format!("track-list/{i}/{k}");
            let kind = match mpv.get_string(&p("type"))?.as_str() {
                "video" => TrackKind::Video,
                "audio" => TrackKind::Audio,
                "sub" => TrackKind::Sub,
                _ => return None,
            };
            Some(Track {
                id: mpv.get_i64(&p("id"))?,
                kind,
                title: mpv.get_string(&p("title")),
                lang: mpv.get_string(&p("lang")),
                codec: mpv.get_string(&p("codec")),
                selected: mpv.get_flag(&p("selected")).unwrap_or(false),
                external: mpv.get_flag(&p("external")).unwrap_or(false),
            })
        })
        .collect()
}

fn refresh_chapters(mpv: &Mpv) -> Vec<Chapter> {
    let count = mpv.get_i64("chapter-list/count").unwrap_or(0);
    (0..count)
        .filter_map(|i| {
            Some(Chapter {
                time: mpv.get_f64(&format!("chapter-list/{i}/time"))?,
                title: mpv
                    .get_string(&format!("chapter-list/{i}/title"))
                    .unwrap_or_else(|| format!("Chapitre {}", i + 1)),
            })
        })
        .collect()
}

fn event_loop(mpv: Arc<Mpv>, shared: Arc<Shared>) {
    loop {
        let ev = mpv.wait_event(1.0);
        let mut changed = true;
        match ev.event_id {
            mpv::MPV_EVENT_NONE => changed = false,
            mpv::MPV_EVENT_SHUTDOWN => break,
            mpv::MPV_EVENT_LOG_MESSAGE => {
                changed = false;
                let msg = unsafe { &*(ev.data as *const mpv::mpv_event_log_message) };
                let text = unsafe { mpv::opt_str(msg.text) }.unwrap_or_default();
                let prefix = unsafe { mpv::opt_str(msg.prefix) }.unwrap_or_default();
                log::warn!("mpv[{prefix}] {}", text.trim_end());
            }
            mpv::MPV_EVENT_FILE_LOADED => {
                let tracks = refresh_tracks(&mpv);
                let chapters = refresh_chapters(&mpv);
                let mut st = shared.state.lock();
                st.loaded = true;
                st.eof = false;
                st.tracks = tracks;
                st.chapters = chapters;
            }
            mpv::MPV_EVENT_END_FILE => {
                let end = unsafe { &*(ev.data as *const mpv::mpv_event_end_file) };
                if end.reason == mpv::MPV_END_FILE_REASON_ERROR {
                    let msg = unsafe { std::ffi::CStr::from_ptr((mpv.lib.fns.mpv_error_string)(end.error)) };
                    shared.state.lock().error = Some(format!("Lecture impossible : {}", msg.to_string_lossy()));
                }
            }
            mpv::MPV_EVENT_VIDEO_RECONFIG | mpv::MPV_EVENT_PLAYBACK_RESTART => {
                shared.wake_renderer();
            }
            mpv::MPV_EVENT_PROPERTY_CHANGE => {
                let prop = unsafe { &*(ev.data as *const mpv::mpv_event_property) };
                let f64v = || (prop.format == mpv::MPV_FORMAT_DOUBLE).then(|| unsafe { *(prop.data as *const f64) });
                let i64v = || (prop.format == mpv::MPV_FORMAT_INT64).then(|| unsafe { *(prop.data as *const i64) });
                let flag = || (prop.format == mpv::MPV_FORMAT_FLAG).then(|| unsafe { *(prop.data as *const i32) != 0 });
                let strv = || {
                    (prop.format == mpv::MPV_FORMAT_STRING)
                        .then(|| unsafe { mpv::opt_str(*(prop.data as *const *const std::ffi::c_char)) })
                        .flatten()
                };
                let mut st = shared.state.lock();
                match ev.reply_userdata {
                    P_TIME => {
                        if let Some(v) = f64v() {
                            st.position = v;
                        } else {
                            changed = false;
                        }
                    }
                    P_DURATION => st.duration = f64v().unwrap_or(0.0),
                    P_PAUSE => st.paused = flag().unwrap_or(st.paused),
                    P_VOLUME => st.volume = f64v().unwrap_or(st.volume),
                    P_MUTE => st.muted = flag().unwrap_or(st.muted),
                    P_SPEED => st.speed = f64v().unwrap_or(1.0),
                    P_EOF => st.eof = flag().unwrap_or(false),
                    P_DW => st.video_size.0 = i64v().unwrap_or(0).max(0) as u32,
                    P_DH => st.video_size.1 = i64v().unwrap_or(0).max(0) as u32,
                    P_TRACKS => {
                        drop(st);
                        let tracks = refresh_tracks(&mpv);
                        st = shared.state.lock();
                        st.tracks = tracks;
                    }
                    P_CHAPTERS => {
                        drop(st);
                        let chapters = refresh_chapters(&mpv);
                        st = shared.state.lock();
                        st.chapters = chapters;
                    }
                    P_CHAPTER => st.chapter = i64v(),
                    P_AB_A => st.ab_a = f64v(),
                    P_AB_B => st.ab_b = f64v(),
                    P_TITLE => {
                        if let Some(t) = strv() {
                            st.title = Some(t);
                        }
                    }
                    P_BUFFERING => st.buffering = flag().unwrap_or(false),
                    P_HWDEC => st.hwdec = strv().filter(|s| s != "no"),
                    P_LOOP => st.loop_file = strv().is_some_and(|s| s != "no"),
                    _ => changed = false,
                }
                if matches!(ev.reply_userdata, P_DW | P_DH) {
                    drop(st);
                    shared.wake_renderer();
                }
            }
            _ => changed = false,
        }
        if changed {
            (shared.notify)();
        }
    }
}
