//! Vignettes affichées : cache mémoire borné au-dessus du cache disque.
//!
//! Images : décodées hors thread UI (4 en parallèle au plus).
//! Vidéos : une instance mpv dédiée, une vignette à la fois, à 10 % de la durée.

use crate::app::Message;
use crate::jobs;
use iced::Task;
use kindle_core::media::{self, MediaKind};
use kindle_core::thumbs::ThumbCache;
use kindle_core::video::{SeekAt, ThumbRequest, Thumbnailer};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Lignes de récents, pellicule.
pub const SMALL: u32 = 256;
/// Cartes de bibliothèque.
pub const LARGE: u32 = 640;

const MAX_ENTRIES: usize = 800;

#[derive(Debug, Clone)]
pub struct ThumbEntry {
    pub key: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Arc<Vec<u8>>,
}

type Key = (PathBuf, u32);

pub struct ThumbStore {
    cache: Option<Arc<ThumbCache>>,
    entries: HashMap<Key, ThumbEntry>,
    order: VecDeque<Key>,
    pending: HashSet<Key>,
    failed: HashSet<Key>,
    video_queue: VecDeque<Key>,
    video_busy: Option<Key>,
    busy_since: Option<std::time::Instant>,
    thumbnailer: Option<Thumbnailer>,
    next_key: u64,
}

impl ThumbStore {
    pub fn new(cache: Option<Arc<ThumbCache>>) -> Self {
        Self {
            cache,
            entries: HashMap::new(),
            order: VecDeque::new(),
            pending: HashSet::new(),
            failed: HashSet::new(),
            video_queue: VecDeque::new(),
            video_busy: None,
            busy_since: None,
            thumbnailer: None,
            next_key: 1,
        }
    }

    pub fn get(&self, path: &Path, size: u32) -> Option<&ThumbEntry> {
        self.entries.get(&(path.to_path_buf(), size))
    }

    /// La meilleure vignette disponible (grande, sinon petite).
    pub fn best(&self, path: &Path) -> Option<&ThumbEntry> {
        self.get(path, LARGE).or_else(|| self.get(path, SMALL))
    }

    pub fn cache(&self) -> Option<Arc<ThumbCache>> {
        self.cache.clone()
    }

    /// Le cache disque s'ouvre en tâche de fond au démarrage.
    pub fn set_cache(&mut self, cache: Option<Arc<ThumbCache>>) {
        self.cache = cache;
        // Ce qui a échoué sans cache peut réussir maintenant.
        self.failed.clear();
    }

    /// Une vignette vidéo qui ne vient pas en 8 s est abandonnée.
    pub fn check_stuck(&mut self, now: std::time::Instant) {
        if let Some(since) = self.busy_since {
            if now.duration_since(since) > std::time::Duration::from_secs(8) {
                self.skip_stuck_video();
            }
        }
    }

    /// Demande les vignettes manquantes.
    pub fn request(&mut self, paths: impl IntoIterator<Item = PathBuf>, size: u32) -> Task<Message> {
        let mut tasks = Vec::new();
        for path in paths {
            let key = (path.clone(), size);
            if self.entries.contains_key(&key) || self.pending.contains(&key) || self.failed.contains(&key) {
                continue;
            }
            self.pending.insert(key.clone());
            match media::kind_of(&path) {
                Some(MediaKind::Image) => {
                    let cache = self.cache.clone();
                    tasks.push(Task::perform(jobs::image_thumbnail(cache, path.clone(), size), move |r| {
                        Message::ThumbReady(path.clone(), size, r.map(Arc::new))
                    }));
                }
                Some(MediaKind::Video) => {
                    let cache = self.cache.clone();
                    // D'abord le cache disque ; mpv seulement en cas d'absence.
                    tasks.push(Task::perform(jobs::cached_thumbnail(cache, path.clone(), size), move |r| {
                        Message::VideoThumbCached(path.clone(), size, r.map(Arc::new))
                    }));
                }
                None => {
                    self.pending.remove(&key);
                }
            }
        }
        Task::batch(tasks)
    }

    pub fn on_ready(&mut self, path: PathBuf, size: u32, thumb: Option<Arc<kindle_core::thumbs::Thumb>>) {
        let key = (path, size);
        self.pending.remove(&key);
        match thumb {
            Some(t) => self.insert(key, &t),
            None => {
                self.failed.insert(key);
            }
        }
    }

    /// Réponse du cache disque pour une vidéo : sinon, file d'attente mpv.
    pub fn on_video_cached(&mut self, path: PathBuf, size: u32, thumb: Option<Arc<kindle_core::thumbs::Thumb>>) {
        match thumb {
            Some(t) => {
                let key = (path, size);
                self.pending.remove(&key);
                self.insert(key, &t);
            }
            None => {
                self.video_queue.push_back((path, size));
                self.pump_video();
            }
        }
    }

    fn pump_video(&mut self) {
        if self.video_busy.is_some() {
            return;
        }
        let Some(key) = self.video_queue.pop_front() else { return };
        if self.thumbnailer.is_none() {
            match Thumbnailer::new(|r| crate::bus::send(Message::VideoThumbRendered(Arc::new(r)))) {
                Ok(t) => self.thumbnailer = Some(t),
                Err(e) => {
                    log::info!("vignettes vidéo indisponibles : {e}");
                    // Pas de mpv : toutes les vidéos en attente échouent.
                    self.pending.remove(&key);
                    self.failed.insert(key);
                    for k in self.video_queue.drain(..) {
                        self.pending.remove(&k);
                        self.failed.insert(k);
                    }
                    return;
                }
            }
        }
        if let Some(t) = &self.thumbnailer {
            let (w, h) = (key.1, key.1 * 9 / 16);
            t.request(ThumbRequest { path: key.0.clone(), at: SeekAt::Fraction(0.1), max_width: w, max_height: h, tag: 0 });
        }
        self.video_busy = Some(key);
        self.busy_since = Some(std::time::Instant::now());
    }

    /// Image produite par mpv : mise en cache disque + mémoire.
    pub fn on_video_rendered(&mut self, result: &kindle_core::video::ThumbResult) -> Task<Message> {
        let Some(key) = self.video_busy.take() else { return Task::none() };
        self.busy_since = None;
        let task = if key.0 == result.path {
            let thumb = kindle_core::thumbs::Thumb::from_image(&result.image);
            self.pending.remove(&key);
            self.insert(key.clone(), &thumb);
            let cache = self.cache.clone();
            let img = result.image.clone();
            let duration = result.duration;
            let path = key.0.clone();
            let size = key.1;
            Task::perform(
                jobs::blocking(move || {
                    if let Some(c) = cache {
                        let _ = c.put(&path, size, &img);
                    }
                    (path, duration)
                }),
                |(path, duration)| Message::MediaInfo(path, None, None, Some(duration)),
            )
        } else {
            self.video_queue.push_front(key);
            Task::none()
        };
        self.pump_video();
        task
    }

    /// Une vignette vidéo n'a pas pu être produite à temps : on passe à la suivante.
    pub fn skip_stuck_video(&mut self) {
        self.busy_since = None;
        if let Some(key) = self.video_busy.take() {
            self.pending.remove(&key);
            self.failed.insert(key);
        }
        self.pump_video();
    }

    fn insert(&mut self, key: Key, t: &kindle_core::thumbs::Thumb) {
        let entry = ThumbEntry { key: self.next_key, width: t.width, height: t.height, pixels: Arc::new(t.rgba.clone()) };
        self.next_key += 1;
        if self.entries.insert(key.clone(), entry).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > MAX_ENTRIES {
            if let Some(old) = self.order.pop_front() {
                self.entries.remove(&old);
            }
        }
    }

    /// Oublie un fichier (supprimé, modifié).
    pub fn invalidate(&mut self, path: &Path) {
        self.entries.retain(|(p, _), _| p != path);
        self.order.retain(|(p, _)| p != path);
        self.failed.retain(|(p, _)| p != path);
    }
}
