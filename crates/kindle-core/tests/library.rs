//! Tests de la bibliothèque (index, récents, favoris, étiquettes, reprise).

use kindle_core::library::{Library, Query, SortOrder};
use kindle_core::MediaKind;
use std::path::{Path, PathBuf};

fn touch(dir: &Path, rel: &str) -> PathBuf {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, rel.as_bytes()).unwrap();
    p
}

#[test]
fn scans_recursively_and_filters() {
    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "Alpes/lac.jpg");
    touch(dir.path(), "Alpes/crete.mp4");
    touch(dir.path(), "voyage/route.mkv");
    touch(dir.path(), "readme.txt");
    touch(dir.path(), ".cache/hidden.jpg");

    let lib = Library::open_in_memory().unwrap();
    lib.add_folder(dir.path()).unwrap();
    assert_eq!(lib.scan_folder(dir.path()).unwrap(), 3);
    assert_eq!(lib.count(), (1, 2));

    let videos = lib.query(&Query { kind: Some(MediaKind::Video), sort: SortOrder::Name, ..Default::default() });
    let names: Vec<_> = videos.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["crete.mp4", "route.mkv"]);

    let search = lib.query(&Query { text: "LAC".into(), ..Default::default() });
    assert_eq!(search.len(), 1);
}

#[test]
fn rescan_reflects_deletions() {
    let dir = tempfile::tempdir().unwrap();
    let a = touch(dir.path(), "a.jpg");
    touch(dir.path(), "b.jpg");
    let lib = Library::open_in_memory().unwrap();
    lib.add_folder(dir.path()).unwrap();
    lib.scan_folder(dir.path()).unwrap();
    std::fs::remove_file(a).unwrap();
    assert_eq!(lib.rescan_all().unwrap(), 1);
    assert_eq!(lib.query(&Query::default()).len(), 1);
}

#[test]
fn tags_and_favorites_are_searchable() {
    let dir = tempfile::tempdir().unwrap();
    let lac = touch(dir.path(), "lac.jpg");
    touch(dir.path(), "dune.jpg");
    let lib = Library::open_in_memory().unwrap();
    lib.scan_folder(dir.path()).unwrap();

    lib.add_tag(&lac, "Paysage").unwrap();
    lib.add_tag(&lac, "Paysage").unwrap(); // idempotent
    assert_eq!(lib.tags_for(&lac), ["Paysage"]);
    assert_eq!(lib.query(&Query { text: "pays".into(), ..Default::default() }).len(), 1);
    assert_eq!(lib.query(&Query { tag: Some("Paysage".into()), ..Default::default() })[0].tags, ["Paysage"]);

    assert!(lib.toggle_favorite(&lac).unwrap());
    assert!(lib.is_favorite(&lac));
    assert_eq!(lib.query(&Query { favorites_only: true, ..Default::default() }).len(), 1);
    assert!(!lib.toggle_favorite(&lac).unwrap());
    assert!(lib.favorites().is_empty());

    lib.remove_tag(&lac, "Paysage").unwrap();
    assert!(lib.tags_for(&lac).is_empty());
}

#[test]
fn recents_are_most_recent_first_and_skip_missing() {
    let dir = tempfile::tempdir().unwrap();
    let a = touch(dir.path(), "a.jpg");
    let b = touch(dir.path(), "b.mp4");
    let lib = Library::open_in_memory().unwrap();
    lib.record_recent(&a).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    lib.record_recent(&b).unwrap();
    let r = lib.recents(10);
    assert_eq!(r.len(), 2);
    assert_eq!(r[0].item.path, b);

    std::fs::remove_file(&b).unwrap();
    assert_eq!(lib.recents(10).len(), 1);
}

#[test]
fn resume_positions() {
    let dir = tempfile::tempdir().unwrap();
    let v = touch(dir.path(), "film.mkv");
    let lib = Library::open_in_memory().unwrap();

    lib.save_position(&v, 272.0, 648.0).unwrap();
    assert_eq!(lib.position(&v), Some(272.0));
    assert!((lib.progress(&v).unwrap() - 0.42).abs() < 0.01);

    // Presque fini : on oublie la position.
    lib.save_position(&v, 645.0, 648.0).unwrap();
    assert_eq!(lib.position(&v), None);
}

#[test]
fn media_info_feeds_subtitles() {
    let dir = tempfile::tempdir().unwrap();
    let p = touch(dir.path(), "lac.jpg");
    let v = touch(dir.path(), "route.mp4");
    let lib = Library::open_in_memory().unwrap();
    lib.set_media_info(&p, Some(4032), Some(2688), None).unwrap();
    lib.set_media_info(&v, None, None, Some(648.0)).unwrap();
    lib.scan_folder(dir.path()).unwrap();
    let items = lib.query(&Query { sort: SortOrder::Name, ..Default::default() });
    assert_eq!(items[0].subtitle(), "Photo · 4\u{202F}032 × 2\u{202F}688");
    assert_eq!(items[1].subtitle(), "Vidéo · 10:48");
}
