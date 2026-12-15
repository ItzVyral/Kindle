//! Tests du cache de miniatures (SQLite).

use image::{Rgba, RgbaImage};
use kindle_core::thumbs::ThumbCache;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

fn write_png(dir: &Path, name: &str, w: u32, h: u32, color: [u8; 4]) -> PathBuf {
    let path = dir.join(name);
    let img = RgbaImage::from_pixel(w, h, Rgba(color));
    img.save(&path).unwrap();
    path
}

fn touch_later(path: &Path) {
    let f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() + Duration::from_secs(120)).unwrap();
}

#[test]
fn miss_then_hit_after_put() {
    let dir = tempfile::tempdir().unwrap();
    let src = write_png(dir.path(), "a.png", 40, 20, [10, 20, 30, 255]);
    let cache = ThumbCache::open_in_memory().unwrap();

    assert!(cache.get(&src, 256).is_none());
    let thumb = RgbaImage::from_pixel(16, 8, Rgba([10, 20, 30, 255]));
    cache.put(&src, 256, &thumb).unwrap();

    let got = cache.get(&src, 256).expect("miniature en cache");
    assert_eq!((got.width, got.height), (16, 8));
    assert_eq!(got.rgba.len(), 16 * 8 * 4);
    // JPEG avec pertes : on tolère un léger écart.
    let px = &got.rgba[0..4];
    assert!((px[0] as i32 - 10).abs() <= 4 && (px[2] as i32 - 30).abs() <= 4, "{px:?}");
}

#[test]
fn sizes_are_cached_independently() {
    let dir = tempfile::tempdir().unwrap();
    let src = write_png(dir.path(), "a.png", 8, 8, [0, 0, 0, 255]);
    let cache = ThumbCache::open_in_memory().unwrap();
    cache.put(&src, 96, &RgbaImage::new(4, 4)).unwrap();
    assert!(cache.contains(&src, 96));
    assert!(!cache.contains(&src, 320));
}

#[test]
fn transparent_thumbnails_keep_alpha() {
    let dir = tempfile::tempdir().unwrap();
    let src = write_png(dir.path(), "t.png", 8, 8, [255, 0, 0, 128]);
    let cache = ThumbCache::open_in_memory().unwrap();
    let thumb = RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 128]));
    cache.put(&src, 64, &thumb).unwrap();
    let got = cache.get(&src, 64).unwrap();
    assert_eq!(&got.rgba[0..4], &[255, 0, 0, 128], "PNG sans perte pour l'alpha");
}

#[test]
fn modified_source_invalidates_entry() {
    let dir = tempfile::tempdir().unwrap();
    let src = write_png(dir.path(), "a.png", 8, 8, [1, 2, 3, 255]);
    let cache = ThumbCache::open_in_memory().unwrap();
    cache.put(&src, 128, &RgbaImage::new(4, 4)).unwrap();
    assert!(cache.get(&src, 128).is_some());

    touch_later(&src);
    assert!(cache.get(&src, 128).is_none(), "la date a changé : entrée périmée");
    assert!(!cache.contains(&src, 128), "l'entrée périmée est supprimée");
}

#[test]
fn get_or_create_generates_once() {
    let dir = tempfile::tempdir().unwrap();
    let src = write_png(dir.path(), "a.png", 8, 8, [5, 5, 5, 255]);
    let cache = ThumbCache::open_in_memory().unwrap();
    let calls = Cell::new(0);
    for _ in 0..3 {
        let t = cache
            .get_or_create(&src, 32, || {
                calls.set(calls.get() + 1);
                Ok(RgbaImage::from_pixel(2, 2, Rgba([5, 5, 5, 255])))
            })
            .unwrap();
        assert_eq!((t.width, t.height), (2, 2));
    }
    assert_eq!(calls.get(), 1);
}

#[test]
fn image_thumbnail_respects_bounds_and_orientation_of_aspect() {
    let dir = tempfile::tempdir().unwrap();
    let src = write_png(dir.path(), "wide.png", 400, 100, [200, 100, 50, 255]);
    let cache = ThumbCache::open_in_memory().unwrap();
    let t = cache.image_thumbnail(&src, 64).unwrap();
    assert!(t.width <= 64 && t.height <= 64);
    assert_eq!(t.width, 64);
    assert_eq!(t.height, 16);
    assert!(cache.contains(&src, 64));
}

#[test]
fn purge_removes_missing_sources() {
    let dir = tempfile::tempdir().unwrap();
    let keep = write_png(dir.path(), "keep.png", 8, 8, [0, 0, 0, 255]);
    let gone = write_png(dir.path(), "gone.png", 8, 8, [0, 0, 0, 255]);
    let cache = ThumbCache::open_in_memory().unwrap();
    cache.put(&keep, 32, &RgbaImage::new(2, 2)).unwrap();
    cache.put(&gone, 32, &RgbaImage::new(2, 2)).unwrap();
    std::fs::remove_file(&gone).unwrap();

    assert_eq!(cache.purge_missing().unwrap(), 1);
    assert!(cache.contains(&keep, 32));
    assert!(!cache.contains(&gone, 32));
}

#[test]
fn trim_evicts_least_recently_used() {
    let dir = tempfile::tempdir().unwrap();
    let cache = ThumbCache::open_in_memory().unwrap();
    let mut paths = Vec::new();
    for i in 0..5 {
        let p = write_png(dir.path(), &format!("{i}.png"), 8, 8, [i as u8, 0, 0, 255]);
        // Bruit pour que chaque entrée pèse quelques Ko.
        let noisy = RgbaImage::from_fn(64, 64, |x, y| Rgba([(x * 7 + y * 13 + i) as u8, (x * y) as u8, y as u8, 255]));
        cache.put(&p, 128, &noisy).unwrap();
        paths.push(p);
    }
    let before = cache.stats().unwrap();
    assert_eq!(before.entries, 5);

    let evicted = cache.trim(before.bytes / 2).unwrap();
    assert!(evicted >= 2, "évincées : {evicted}");
    let after = cache.stats().unwrap();
    assert!(after.bytes <= before.bytes / 2);
    assert_eq!(after.entries as usize, 5 - evicted);
}

#[test]
fn persists_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let src = write_png(dir.path(), "a.png", 8, 8, [9, 9, 9, 255]);
    let db = dir.path().join("thumbs.db");
    {
        let cache = ThumbCache::open(&db).unwrap();
        cache.put(&src, 48, &RgbaImage::from_pixel(3, 3, Rgba([9, 9, 9, 255]))).unwrap();
    }
    let cache = ThumbCache::open(&db).unwrap();
    assert!(cache.get(&src, 48).is_some());
}

#[test]
fn clear_empties_cache() {
    let dir = tempfile::tempdir().unwrap();
    let src = write_png(dir.path(), "a.png", 8, 8, [9, 9, 9, 255]);
    let cache = ThumbCache::open_in_memory().unwrap();
    cache.put(&src, 48, &RgbaImage::new(3, 3)).unwrap();
    cache.clear().unwrap();
    assert_eq!(cache.stats().unwrap().entries, 0);
}
