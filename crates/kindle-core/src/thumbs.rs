//! Cache disque des miniatures (SQLite, `thumbs.db`).
//!
//! Chaque entrée est indexée par (chemin, taille demandée) et validée par la
//! date de modification et la taille du fichier source : une photo modifiée
//! est régénérée automatiquement. Les miniatures opaques sont stockées en
//! JPEG, les autres en PNG. Le cache est borné (éviction LRU via `trim`).

use image::RgbaImage;
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use std::io::Cursor;
use std::path::Path;
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    /// RGBA 8 bits.
    pub rgba: Vec<u8>,
}

impl Thumb {
    pub fn from_image(img: &RgbaImage) -> Self {
        Self { width: img.width(), height: img.height(), rgba: img.as_raw().clone() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheStats {
    pub entries: u64,
    pub bytes: u64,
}

pub struct ThumbCache {
    conn: Mutex<Connection>,
}

impl std::fmt::Debug for ThumbCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ThumbCache")
    }
}

/// Signature d'un fichier source : (mtime en ms, taille en octets).
fn signature(path: &Path) -> Option<(i64, i64)> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis() as i64;
    Some((mtime, meta.len() as i64))
}

fn key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn now() -> i64 {
    crate::timefmt::now_unix()
}

impl ThumbCache {
    pub fn open(path: &Path) -> crate::Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    /// Ouvre le cache par défaut de l'utilisateur.
    pub fn open_default() -> crate::Result<Self> {
        Self::open(&crate::paths::thumbs_db())
    }

    pub fn open_in_memory() -> crate::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> crate::Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS thumbs (
                 path     TEXT    NOT NULL,
                 size     INTEGER NOT NULL,
                 mtime    INTEGER NOT NULL,
                 fsize    INTEGER NOT NULL,
                 width    INTEGER NOT NULL,
                 height   INTEGER NOT NULL,
                 format   INTEGER NOT NULL,
                 data     BLOB    NOT NULL,
                 accessed INTEGER NOT NULL,
                 PRIMARY KEY (path, size)
             );
             CREATE INDEX IF NOT EXISTS thumbs_accessed ON thumbs(accessed);",
        )?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    /// Miniature en cache, si elle existe et que la source n'a pas changé.
    pub fn get(&self, path: &Path, size: u32) -> Option<Thumb> {
        let (mtime, fsize) = signature(path)?;
        let k = key(path);
        let conn = self.conn.lock();
        let row: Option<(i64, i64, u32, u32, i64, Vec<u8>)> = conn
            .query_row(
                "SELECT mtime, fsize, width, height, format, data FROM thumbs WHERE path = ?1 AND size = ?2",
                params![k, size],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()
            .ok()
            .flatten();
        let (m, f, w, h, _format, data) = row?;
        if m != mtime || f != fsize {
            let _ = conn.execute("DELETE FROM thumbs WHERE path = ?1 AND size = ?2", params![k, size]);
            return None;
        }
        let _ = conn.execute(
            "UPDATE thumbs SET accessed = ?3 WHERE path = ?1 AND size = ?2",
            params![k, size, now()],
        );
        drop(conn);
        let img = image::load_from_memory(&data).ok()?.into_rgba8();
        if img.dimensions() != (w, h) {
            return None;
        }
        Some(Thumb { width: w, height: h, rgba: img.into_raw() })
    }

    /// Enregistre une miniature pour `path`.
    pub fn put(&self, path: &Path, size: u32, img: &RgbaImage) -> crate::Result<()> {
        let (mtime, fsize) = signature(path).ok_or_else(|| crate::Error::Other("source introuvable".into()))?;
        let opaque = img.pixels().all(|p| p[3] == 255);
        let mut data = Vec::new();
        let format = if opaque {
            let rgb = image::DynamicImage::ImageRgba8(img.clone()).into_rgb8();
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(Cursor::new(&mut data), 86);
            enc.encode_image(&rgb)?;
            1
        } else {
            img.write_to(&mut Cursor::new(&mut data), image::ImageFormat::Png)?;
            2
        };
        self.conn.lock().execute(
            "INSERT OR REPLACE INTO thumbs (path, size, mtime, fsize, width, height, format, data, accessed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![key(path), size, mtime, fsize, img.width(), img.height(), format, data, now()],
        )?;
        Ok(())
    }

    /// Renvoie la miniature en cache ou la génère avec `make` puis la stocke.
    pub fn get_or_create(
        &self,
        path: &Path,
        size: u32,
        make: impl FnOnce() -> crate::Result<RgbaImage>,
    ) -> crate::Result<Thumb> {
        if let Some(t) = self.get(path, size) {
            return Ok(t);
        }
        let img = make()?;
        if let Err(e) = self.put(path, size, &img) {
            log::debug!("miniature non mise en cache pour {} : {e}", path.display());
        }
        // Relecture depuis l'image fraîche (pas de perte JPEG à la première vue).
        Ok(Thumb::from_image(&img))
    }

    /// Miniature d'image standard (décodage + réduction), via le cache.
    pub fn image_thumbnail(&self, path: &Path, size: u32) -> crate::Result<Thumb> {
        self.get_or_create(path, size, || crate::decode::thumbnail(path, size))
    }

    pub fn contains(&self, path: &Path, size: u32) -> bool {
        self.conn
            .lock()
            .query_row(
                "SELECT 1 FROM thumbs WHERE path = ?1 AND size = ?2",
                params![key(path), size],
                |_| Ok(()),
            )
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    pub fn remove(&self, path: &Path) -> crate::Result<()> {
        self.conn.lock().execute("DELETE FROM thumbs WHERE path = ?1", params![key(path)])?;
        Ok(())
    }

    /// Supprime les entrées dont la source n'existe plus. Renvoie leur nombre.
    pub fn purge_missing(&self) -> crate::Result<usize> {
        let paths: Vec<String> = {
            let conn = self.conn.lock();
            let mut stmt = conn.prepare("SELECT DISTINCT path FROM thumbs")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.filter_map(Result::ok).collect()
        };
        let missing: Vec<String> = paths.into_iter().filter(|p| !Path::new(p).exists()).collect();
        let conn = self.conn.lock();
        let mut removed = 0;
        for p in &missing {
            removed += conn.execute("DELETE FROM thumbs WHERE path = ?1", params![p])?;
        }
        Ok(removed)
    }

    /// Évince les miniatures les moins récemment vues jusqu'à `max_bytes`.
    pub fn trim(&self, max_bytes: u64) -> crate::Result<usize> {
        let conn = self.conn.lock();
        let total: i64 = conn.query_row("SELECT COALESCE(SUM(LENGTH(data)), 0) FROM thumbs", [], |r| r.get(0))?;
        let mut excess = total - max_bytes as i64;
        if excess <= 0 {
            return Ok(0);
        }
        let victims: Vec<(String, u32, i64)> = {
            let mut stmt = conn.prepare("SELECT path, size, LENGTH(data) FROM thumbs ORDER BY accessed ASC")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            let mut out = Vec::new();
            for row in rows.flatten() {
                if excess <= 0 {
                    break;
                }
                excess -= row.2;
                out.push(row);
            }
            out
        };
        for (p, s, _) in &victims {
            conn.execute("DELETE FROM thumbs WHERE path = ?1 AND size = ?2", params![p, s])?;
        }
        Ok(victims.len())
    }

    pub fn clear(&self) -> crate::Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM thumbs", [])?;
        let _ = conn.execute_batch("VACUUM;");
        Ok(())
    }

    pub fn stats(&self) -> crate::Result<CacheStats> {
        let conn = self.conn.lock();
        let (entries, bytes): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(LENGTH(data)), 0) FROM thumbs",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(CacheStats { entries: entries as u64, bytes: bytes as u64 })
    }
}
