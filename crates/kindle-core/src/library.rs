//! Bibliothèque : dossiers suivis, index des médias, récents, favoris,
//! étiquettes et positions de reprise vidéo (SQLite, `library.db`).
//!
//! Les fichiers ne sont jamais déplacés : Kindle les lit à leur emplacement.

use crate::media::{self, MediaKind};
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct MediaItem {
    pub path: PathBuf,
    pub kind: MediaKind,
    pub name: String,
    pub size: u64,
    pub mtime: i64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration: Option<f64>,
    pub tags: Vec<String>,
    pub favorite: bool,
}

impl MediaItem {
    /// Sous-titre façon maquette : « Vidéo · 10:48 » ou « Photo · 4 032 × 2 688 ».
    pub fn subtitle(&self) -> String {
        match self.kind {
            MediaKind::Video => match self.duration {
                Some(d) => format!("Vidéo · {}", crate::timefmt::duration(d)),
                None => "Vidéo".into(),
            },
            MediaKind::Image => match (self.width, self.height) {
                (Some(w), Some(h)) => format!(
                    "Photo · {} × {}",
                    media::group_thousands(w as u64),
                    media::group_thousands(h as u64)
                ),
                _ => "Photo".into(),
            },
        }
    }

    pub fn display_name(&self) -> &str {
        &self.name
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecentEntry {
    pub item: MediaItem,
    pub opened: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    #[default]
    Recent,
    Name,
    Size,
}

impl SortOrder {
    pub const ALL: [SortOrder; 3] = [SortOrder::Recent, SortOrder::Name, SortOrder::Size];
}

impl std::fmt::Display for SortOrder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SortOrder::Recent => "Récents",
            SortOrder::Name => "Nom",
            SortOrder::Size => "Taille",
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct Query {
    pub kind: Option<MediaKind>,
    pub text: String,
    pub tag: Option<String>,
    pub favorites_only: bool,
    pub folder: Option<PathBuf>,
    pub sort: SortOrder,
}

pub struct Library {
    conn: Mutex<Connection>,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Library")
    }
}

fn key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn kind_to_i(kind: MediaKind) -> i64 {
    match kind {
        MediaKind::Image => 0,
        MediaKind::Video => 1,
    }
}

fn kind_from_i(i: i64) -> MediaKind {
    if i == 1 {
        MediaKind::Video
    } else {
        MediaKind::Image
    }
}

impl Library {
    pub fn open(path: &Path) -> crate::Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_default() -> crate::Result<Self> {
        Self::open(&crate::paths::library_db())
    }

    pub fn open_in_memory() -> crate::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> crate::Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS folders (path TEXT PRIMARY KEY, added INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS items (
                 path TEXT PRIMARY KEY, kind INTEGER NOT NULL, name TEXT NOT NULL, folder TEXT NOT NULL,
                 size INTEGER NOT NULL, mtime INTEGER NOT NULL,
                 width INTEGER, height INTEGER, duration REAL
             );
             CREATE INDEX IF NOT EXISTS items_folder ON items(folder);
             CREATE TABLE IF NOT EXISTS recents (path TEXT PRIMARY KEY, kind INTEGER NOT NULL, opened INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS favorites (path TEXT PRIMARY KEY, added INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS tags (path TEXT NOT NULL, tag TEXT NOT NULL, PRIMARY KEY (path, tag));
             CREATE TABLE IF NOT EXISTS positions (
                 path TEXT PRIMARY KEY, seconds REAL NOT NULL, duration REAL NOT NULL, updated INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS media_info (
                 path TEXT PRIMARY KEY, width INTEGER, height INTEGER, duration REAL
             );",
        )?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    // ---- Dossiers -------------------------------------------------------

    pub fn add_folder(&self, path: &Path) -> crate::Result<()> {
        self.conn.lock().execute(
            "INSERT OR IGNORE INTO folders (path, added) VALUES (?1, ?2)",
            params![key(path), crate::timefmt::now_unix()],
        )?;
        Ok(())
    }

    pub fn remove_folder(&self, path: &Path) -> crate::Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM folders WHERE path = ?1", params![key(path)])?;
        conn.execute(
            "DELETE FROM items WHERE folder = ?1 OR folder LIKE ?2",
            params![key(path), format!("{}/%", key(path))],
        )?;
        Ok(())
    }

    pub fn folders(&self) -> Vec<PathBuf> {
        let conn = self.conn.lock();
        let Ok(mut stmt) = conn.prepare("SELECT path FROM folders ORDER BY added") else { return Vec::new() };
        stmt.query_map([], |r| r.get::<_, String>(0))
            .map(|rows| rows.filter_map(Result::ok).map(PathBuf::from).collect())
            .unwrap_or_default()
    }

    /// Indexe récursivement un dossier suivi. Renvoie le nombre de médias.
    pub fn scan_folder(&self, root: &Path) -> crate::Result<usize> {
        let mut found = Vec::new();
        for entry in walkdir::WalkDir::new(root)
            .max_depth(12)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| !is_hidden(e))
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let Some(kind) = media::kind_of(path) else { continue };
            let Ok(meta) = entry.metadata() else { continue };
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            found.push((path.to_path_buf(), kind, meta.len(), mtime));
        }

        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let root_key = key(root);
        tx.execute(
            "DELETE FROM items WHERE folder = ?1 OR folder LIKE ?2",
            params![root_key, format!("{root_key}/%")],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO items (path, kind, name, folder, size, mtime, width, height, duration)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, m.width, m.height, m.duration
                 FROM (SELECT 1) LEFT JOIN media_info m ON m.path = ?1",
            )?;
            for (path, kind, size, mtime) in &found {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let folder = path.parent().map(key).unwrap_or_default();
                stmt.execute(params![key(path), kind_to_i(*kind), name, folder, *size as i64, mtime])?;
            }
        }
        tx.commit()?;
        Ok(found.len())
    }

    /// Réindexe tous les dossiers suivis.
    pub fn rescan_all(&self) -> crate::Result<usize> {
        let mut total = 0;
        for folder in self.folders() {
            if folder.exists() {
                total += self.scan_folder(&folder)?;
            }
        }
        Ok(total)
    }

    // ---- Requêtes ---------------------------------------------------------

    pub fn query(&self, q: &Query) -> Vec<MediaItem> {
        let conn = self.conn.lock();
        let mut sql = String::from(
            "SELECT i.path, i.kind, i.name, i.size, i.mtime, i.width, i.height, i.duration,
                    (SELECT GROUP_CONCAT(tag, '\u{1f}') FROM tags t WHERE t.path = i.path),
                    EXISTS(SELECT 1 FROM favorites f WHERE f.path = i.path)
             FROM items i WHERE 1 = 1",
        );
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(kind) = q.kind {
            sql.push_str(" AND i.kind = ?");
            args.push(kind_to_i(kind).into());
        }
        if !q.text.trim().is_empty() {
            sql.push_str(
                " AND (i.name LIKE ? ESCAPE '\\' OR EXISTS(SELECT 1 FROM tags t WHERE t.path = i.path AND t.tag LIKE ? ESCAPE '\\'))",
            );
            let pattern = format!("%{}%", escape_like(q.text.trim()));
            args.push(pattern.clone().into());
            args.push(pattern.into());
        }
        if let Some(tag) = &q.tag {
            sql.push_str(" AND EXISTS(SELECT 1 FROM tags t WHERE t.path = i.path AND t.tag = ?)");
            args.push(tag.clone().into());
        }
        if q.favorites_only {
            sql.push_str(" AND EXISTS(SELECT 1 FROM favorites f WHERE f.path = i.path)");
        }
        if let Some(folder) = &q.folder {
            sql.push_str(" AND (i.folder = ? OR i.folder LIKE ?)");
            args.push(key(folder).into());
            args.push(format!("{}/%", key(folder)).into());
        }
        sql.push_str(match q.sort {
            SortOrder::Recent => " ORDER BY i.mtime DESC",
            SortOrder::Name => " ORDER BY i.name COLLATE NOCASE ASC",
            SortOrder::Size => " ORDER BY i.size DESC",
        });
        let Ok(mut stmt) = conn.prepare(&sql) else { return Vec::new() };
        let rows = stmt.query_map(rusqlite::params_from_iter(args), row_to_item);
        let mut items: Vec<MediaItem> = rows.map(|r| r.filter_map(Result::ok).collect()).unwrap_or_default();
        if q.sort == SortOrder::Name {
            items.sort_by(|a, b| crate::natural::compare(&a.name, &b.name));
        }
        items
    }

    pub fn count(&self) -> (usize, usize) {
        let conn = self.conn.lock();
        let c = |k: i64| -> usize {
            conn.query_row("SELECT COUNT(*) FROM items WHERE kind = ?1", params![k], |r| r.get::<_, i64>(0))
                .unwrap_or(0) as usize
        };
        (c(0), c(1))
    }

    /// Informations d'un fichier quelconque (indexé ou non).
    pub fn item(&self, path: &Path) -> Option<MediaItem> {
        let kind = media::kind_of(path)?;
        let meta = std::fs::metadata(path).ok();
        let conn = self.conn.lock();
        let info: Option<(Option<u32>, Option<u32>, Option<f64>)> = conn
            .query_row(
                "SELECT width, height, duration FROM media_info WHERE path = ?1",
                params![key(path)],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .ok()
            .flatten();
        let tags = tags_locked(&conn, path);
        let favorite = conn
            .query_row("SELECT 1 FROM favorites WHERE path = ?1", params![key(path)], |_| Ok(()))
            .optional()
            .ok()
            .flatten()
            .is_some();
        let (width, height, duration) = info.unwrap_or((None, None, None));
        Some(MediaItem {
            path: path.to_path_buf(),
            kind,
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
            mtime: meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0),
            width,
            height,
            duration,
            tags,
            favorite,
        })
    }

    /// Mémorise dimensions/durée découvertes au décodage ou à la lecture.
    pub fn set_media_info(
        &self,
        path: &Path,
        width: Option<u32>,
        height: Option<u32>,
        duration: Option<f64>,
    ) -> crate::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO media_info (path, width, height, duration) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(path) DO UPDATE SET
                 width = COALESCE(excluded.width, width),
                 height = COALESCE(excluded.height, height),
                 duration = COALESCE(excluded.duration, duration)",
            params![key(path), width, height, duration],
        )?;
        conn.execute(
            "UPDATE items SET width = COALESCE(?2, width), height = COALESCE(?3, height),
                              duration = COALESCE(?4, duration) WHERE path = ?1",
            params![key(path), width, height, duration],
        )?;
        Ok(())
    }

    // ---- Récents ----------------------------------------------------------

    pub fn record_recent(&self, path: &Path) -> crate::Result<()> {
        let Some(kind) = media::kind_of(path) else { return Ok(()) };
        let conn = self.conn.lock();
        conn.execute(
            "INSERT OR REPLACE INTO recents (path, kind, opened) VALUES (?1, ?2, ?3)",
            params![key(path), kind_to_i(kind), crate::timefmt::now_unix()],
        )?;
        // On garde les 200 plus récents.
        conn.execute(
            "DELETE FROM recents WHERE path NOT IN (SELECT path FROM recents ORDER BY opened DESC LIMIT 200)",
            [],
        )?;
        Ok(())
    }

    pub fn recents(&self, limit: usize) -> Vec<RecentEntry> {
        let entries: Vec<(String, i64)> = {
            let conn = self.conn.lock();
            let Ok(mut stmt) = conn.prepare("SELECT path, opened FROM recents ORDER BY opened DESC LIMIT ?1") else {
                return Vec::new();
            };
            stmt.query_map(params![limit as i64 * 2], |r| Ok((r.get(0)?, r.get(1)?)))
                .map(|rows| rows.filter_map(Result::ok).collect())
                .unwrap_or_default()
        };
        entries
            .into_iter()
            .filter_map(|(p, opened)| {
                let path = PathBuf::from(p);
                path.exists().then(|| self.item(&path)).flatten().map(|item| RecentEntry { item, opened })
            })
            .take(limit)
            .collect()
    }

    pub fn remove_recent(&self, path: &Path) -> crate::Result<()> {
        self.conn.lock().execute("DELETE FROM recents WHERE path = ?1", params![key(path)])?;
        Ok(())
    }

    pub fn clear_recents(&self) -> crate::Result<()> {
        self.conn.lock().execute("DELETE FROM recents", [])?;
        Ok(())
    }

    // ---- Favoris ----------------------------------------------------------

    /// Bascule le favori ; renvoie le nouvel état.
    pub fn toggle_favorite(&self, path: &Path) -> crate::Result<bool> {
        let conn = self.conn.lock();
        let removed = conn.execute("DELETE FROM favorites WHERE path = ?1", params![key(path)])?;
        if removed == 0 {
            conn.execute(
                "INSERT INTO favorites (path, added) VALUES (?1, ?2)",
                params![key(path), crate::timefmt::now_unix()],
            )?;
        }
        Ok(removed == 0)
    }

    pub fn is_favorite(&self, path: &Path) -> bool {
        self.conn
            .lock()
            .query_row("SELECT 1 FROM favorites WHERE path = ?1", params![key(path)], |_| Ok(()))
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    pub fn favorites(&self) -> Vec<MediaItem> {
        let paths: Vec<String> = {
            let conn = self.conn.lock();
            let Ok(mut stmt) = conn.prepare("SELECT path FROM favorites ORDER BY added DESC") else {
                return Vec::new();
            };
            stmt.query_map([], |r| r.get(0))
                .map(|rows| rows.filter_map(Result::ok).collect())
                .unwrap_or_default()
        };
        paths.into_iter().filter_map(|p| self.item(Path::new(&p))).collect()
    }

    // ---- Étiquettes -------------------------------------------------------

    pub fn add_tag(&self, path: &Path, tag: &str) -> crate::Result<()> {
        let tag = tag.trim();
        if tag.is_empty() {
            return Ok(());
        }
        self.conn
            .lock()
            .execute("INSERT OR IGNORE INTO tags (path, tag) VALUES (?1, ?2)", params![key(path), tag])?;
        Ok(())
    }

    pub fn remove_tag(&self, path: &Path, tag: &str) -> crate::Result<()> {
        self.conn
            .lock()
            .execute("DELETE FROM tags WHERE path = ?1 AND tag = ?2", params![key(path), tag])?;
        Ok(())
    }

    pub fn tags_for(&self, path: &Path) -> Vec<String> {
        tags_locked(&self.conn.lock(), path)
    }

    pub fn all_tags(&self) -> Vec<(String, usize)> {
        let conn = self.conn.lock();
        let Ok(mut stmt) = conn.prepare("SELECT tag, COUNT(*) FROM tags GROUP BY tag ORDER BY COUNT(*) DESC") else {
            return Vec::new();
        };
        stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize)))
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    // ---- Reprise de lecture -------------------------------------------------

    pub fn save_position(&self, path: &Path, seconds: f64, duration: f64) -> crate::Result<()> {
        let conn = self.conn.lock();
        // Terminé (ou presque) : on repartira du début.
        if duration > 0.0 && (seconds < 5.0 || seconds > duration - 10.0) {
            conn.execute("DELETE FROM positions WHERE path = ?1", params![key(path)])?;
            return Ok(());
        }
        conn.execute(
            "INSERT OR REPLACE INTO positions (path, seconds, duration, updated) VALUES (?1, ?2, ?3, ?4)",
            params![key(path), seconds, duration, crate::timefmt::now_unix()],
        )?;
        Ok(())
    }

    /// Position de reprise, si la vidéo a été interrompue en cours de route.
    pub fn position(&self, path: &Path) -> Option<f64> {
        self.conn
            .lock()
            .query_row("SELECT seconds FROM positions WHERE path = ?1", params![key(path)], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    /// Progression 0..1 pour les barres de reprise des vignettes.
    pub fn progress(&self, path: &Path) -> Option<f32> {
        self.conn
            .lock()
            .query_row(
                "SELECT seconds, duration FROM positions WHERE path = ?1",
                params![key(path)],
                |r| Ok((r.get::<_, f64>(0)?, r.get::<_, f64>(1)?)),
            )
            .optional()
            .ok()
            .flatten()
            .filter(|(_, d)| *d > 0.0)
            .map(|(s, d)| (s / d).clamp(0.0, 1.0) as f32)
    }

    /// Oublie un fichier supprimé.
    pub fn forget(&self, path: &Path) -> crate::Result<()> {
        let conn = self.conn.lock();
        for table in ["items", "recents", "favorites", "tags", "positions", "media_info"] {
            conn.execute(&format!("DELETE FROM {table} WHERE path = ?1"), params![key(path)])?;
        }
        Ok(())
    }
}

fn tags_locked(conn: &Connection, path: &Path) -> Vec<String> {
    let Ok(mut stmt) = conn.prepare("SELECT tag FROM tags WHERE path = ?1 ORDER BY tag") else { return Vec::new() };
    stmt.query_map(params![key(path)], |r| r.get(0))
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
}

fn row_to_item(r: &rusqlite::Row<'_>) -> rusqlite::Result<MediaItem> {
    let tags: Option<String> = r.get(8)?;
    Ok(MediaItem {
        path: PathBuf::from(r.get::<_, String>(0)?),
        kind: kind_from_i(r.get(1)?),
        name: r.get(2)?,
        size: r.get::<_, i64>(3)? as u64,
        mtime: r.get(4)?,
        width: r.get(5)?,
        height: r.get(6)?,
        duration: r.get(7)?,
        tags: tags
            .map(|t| t.split('\u{1f}').map(str::to_string).collect())
            .unwrap_or_default(),
        favorite: r.get::<_, i64>(9)? != 0,
    })
}

fn escape_like(s: &str) -> String {
    s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

fn is_hidden(entry: &walkdir::DirEntry) -> bool {
    entry.depth() > 0
        && entry
            .file_name()
            .to_str()
            .map(|s| s.starts_with('.') || s.eq_ignore_ascii_case("$RECYCLE.BIN"))
            .unwrap_or(false)
}
