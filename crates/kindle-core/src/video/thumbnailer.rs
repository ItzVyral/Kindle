//! Miniatures vidéo : une instance mpv muette et en pause, dédiée aux
//! aperçus de la barre de lecture et aux vignettes de la bibliothèque.
//!
//! Les demandes se remplacent : seule la plus récente est traitée, ce qui
//! garde le survol de la barre fluide même sur de gros fichiers.

use super::mpv::{self, Mpv, SwRenderer};
use super::{fit_render_size, AlignedBuf, VideoFrame};
use parking_lot::{Condvar, Mutex};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeekAt {
    Seconds(f64),
    /// Fraction de la durée (0..1), pour les vignettes de bibliothèque.
    Fraction(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThumbRequest {
    pub path: PathBuf,
    pub at: SeekAt,
    pub max_width: u32,
    pub max_height: u32,
    /// Rendu à l'appelant tel quel, pour associer la réponse.
    pub tag: u64,
}

#[derive(Debug, Clone)]
pub struct ThumbResult {
    pub tag: u64,
    pub path: PathBuf,
    pub seconds: f64,
    pub duration: f64,
    pub image: image::RgbaImage,
}

struct Inner {
    pending: Mutex<Option<ThumbRequest>>,
    wake: Condvar,
    quit: AtomicBool,
    frame_ready: Mutex<bool>,
    frame_cond: Condvar,
}

unsafe extern "C" fn on_update(user: *mut c_void) {
    let inner = &*(user as *const Inner);
    *inner.frame_ready.lock() = true;
    inner.frame_cond.notify_all();
}

pub struct Thumbnailer {
    inner: Arc<Inner>,
    thread: Option<JoinHandle<()>>,
}

impl Thumbnailer {
    /// `deliver` reçoit chaque miniature produite (depuis le thread de travail).
    pub fn new(deliver: impl Fn(ThumbResult) + Send + 'static) -> Result<Self, String> {
        // Vérifie tout de suite que libmpv est disponible.
        mpv::library()?;
        let inner = Arc::new(Inner {
            pending: Mutex::new(None),
            wake: Condvar::new(),
            quit: AtomicBool::new(false),
            frame_ready: Mutex::new(false),
            frame_cond: Condvar::new(),
        });
        let worker_inner = inner.clone();
        let thread = std::thread::Builder::new()
            .name("kindle-video-thumbs".into())
            .spawn(move || {
                if let Err(e) = worker(worker_inner, deliver) {
                    log::warn!("miniatures vidéo désactivées : {e}");
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { inner, thread: Some(thread) })
    }

    /// Remplace la demande en attente.
    pub fn request(&self, req: ThumbRequest) {
        *self.inner.pending.lock() = Some(req);
        self.inner.wake.notify_one();
    }

    pub fn cancel(&self) {
        *self.inner.pending.lock() = None;
    }
}

impl Drop for Thumbnailer {
    fn drop(&mut self) {
        self.inner.quit.store(true, Ordering::SeqCst);
        self.inner.wake.notify_all();
        self.inner.frame_cond.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn worker(inner: Arc<Inner>, deliver: impl Fn(ThumbResult)) -> Result<(), String> {
    let mpv = Mpv::create()?;
    for (k, v) in [
        ("vo", "libmpv"),
        ("aid", "no"),
        ("sid", "no"),
        ("audio", "no"),
        ("pause", "yes"),
        ("keep-open", "always"),
        ("idle", "yes"),
        ("hr-seek", "no"),
        ("hwdec", "no"),
        ("terminal", "no"),
        ("osd-level", "0"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("sub-auto", "no"),
        ("demuxer-readahead-secs", "0"),
        ("cache", "no"),
    ] {
        let _ = mpv.set_option(k, v);
    }
    mpv.initialize()?;
    let renderer = unsafe { SwRenderer::new(&mpv, on_update, Arc::as_ptr(&inner) as *mut c_void)? };
    let mut loaded: Option<PathBuf> = None;

    loop {
        let req = {
            let mut pending = inner.pending.lock();
            while pending.is_none() && !inner.quit.load(Ordering::SeqCst) {
                inner.wake.wait(&mut pending);
            }
            if inner.quit.load(Ordering::SeqCst) {
                break;
            }
            pending.take().expect("demande présente")
        };

        if loaded.as_deref() != Some(req.path.as_path()) {
            if mpv.command(&["loadfile", &req.path.to_string_lossy()]).is_err() || !wait_loaded(&mpv, &inner) {
                loaded = None;
                continue;
            }
            loaded = Some(req.path.clone());
        }

        let duration = mpv.get_f64("duration").unwrap_or(0.0);
        let seconds = match req.at {
            SeekAt::Seconds(s) => s,
            SeekAt::Fraction(f) => duration * f.clamp(0.0, 1.0),
        }
        .clamp(0.0, (duration - 0.1).max(0.0));

        *inner.frame_ready.lock() = false;
        if mpv.command(&["seek", &format!("{seconds:.3}"), "absolute+keyframes"]).is_err() {
            continue;
        }
        if !wait_frame(&inner, &renderer) {
            continue;
        }
        // Une demande plus récente est arrivée : inutile de rendre celle-ci.
        if inner.pending.lock().is_some() {
            continue;
        }
        let video = (
            mpv.get_i64("dwidth").unwrap_or(0).max(0) as u32,
            mpv.get_i64("dheight").unwrap_or(0).max(0) as u32,
        );
        if video.0 == 0 || video.1 == 0 {
            continue;
        }
        let (w, h) = fit_render_size(video, (req.max_width, req.max_height));
        let stride = w as usize * 4;
        let mut data = AlignedBuf::new(stride * h as usize);
        if !renderer.render(w, h, stride, &mut data) {
            continue;
        }
        let frame = VideoFrame { width: w, height: h, stride, data, generation: 0 };
        deliver(ThumbResult { tag: req.tag, path: req.path, seconds, duration, image: frame.to_rgba() });
    }
    drop(renderer);
    Ok(())
}

fn wait_loaded(mpv: &Mpv, inner: &Inner) -> bool {
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline && !inner.quit.load(Ordering::SeqCst) {
        let ev = mpv.wait_event(0.25);
        match ev.event_id {
            mpv::MPV_EVENT_FILE_LOADED => return true,
            mpv::MPV_EVENT_END_FILE => {
                let end = unsafe { &*(ev.data as *const mpv::mpv_event_end_file) };
                if end.reason == mpv::MPV_END_FILE_REASON_ERROR {
                    return false;
                }
            }
            mpv::MPV_EVENT_SHUTDOWN => return false,
            _ => {}
        }
    }
    false
}

fn wait_frame(inner: &Inner, renderer: &SwRenderer) -> bool {
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        {
            let mut ready = inner.frame_ready.lock();
            while !*ready && !inner.quit.load(Ordering::SeqCst) {
                if inner.frame_cond.wait_until(&mut ready, deadline).timed_out() {
                    return false;
                }
            }
            *ready = false;
        }
        if inner.quit.load(Ordering::SeqCst) {
            return false;
        }
        if renderer.update() & mpv::MPV_RENDER_UPDATE_FRAME != 0 {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
    }
}
