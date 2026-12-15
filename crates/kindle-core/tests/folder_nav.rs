//! Tests de la navigation dans un dossier.

use kindle_core::folder::{list_dir, FolderNav};
use kindle_core::MediaKind;
use std::path::{Path, PathBuf};

fn touch(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, b"x").unwrap();
    p
}

fn names(nav: &FolderNav) -> Vec<String> {
    nav.entries()
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

fn setup() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    for n in ["img10.jpg", "img2.jpg", "img1.png", "notes.txt", "clip.mp4", "Zeta.webp", "alpha.HEIC"] {
        touch(dir.path(), n);
    }
    std::fs::create_dir(dir.path().join("sub.jpg")).unwrap(); // un dossier, pas un fichier
    let current = dir.path().join("img2.jpg");
    (dir, current)
}

#[test]
fn lists_same_kind_in_natural_order() {
    let (_dir, current) = setup();
    let nav = FolderNav::open(&current).unwrap();
    assert_eq!(names(&nav), ["alpha.HEIC", "img1.png", "img2.jpg", "img10.jpg", "Zeta.webp"]);
    assert_eq!(nav.current(), Some(current.as_path()));
    assert_eq!(nav.index(), 2);
}

#[test]
fn next_and_prev_wrap_around() {
    let (_dir, current) = setup();
    let mut nav = FolderNav::open(&current).unwrap();
    assert!(nav.next().unwrap().ends_with("img10.jpg"));
    assert!(nav.next().unwrap().ends_with("Zeta.webp"));
    assert!(nav.next().unwrap().ends_with("alpha.HEIC"), "bouclage en fin de liste");
    assert!(nav.prev().unwrap().ends_with("Zeta.webp"), "bouclage au début");
}

#[test]
fn first_last_and_go_to() {
    let (_dir, current) = setup();
    let mut nav = FolderNav::open(&current).unwrap();
    assert!(nav.last().unwrap().ends_with("Zeta.webp"));
    assert!(nav.first().unwrap().ends_with("alpha.HEIC"));
    assert!(nav.go_to(3).unwrap().ends_with("img10.jpg"));
    assert!(nav.go_to(99).unwrap().ends_with("img10.jpg"), "index hors limites ignoré");
}

#[test]
fn neighbors_are_ordered_by_distance() {
    let (_dir, current) = setup();
    let nav = FolderNav::open(&current).unwrap();
    let n: Vec<String> = nav
        .neighbors(2)
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(n, ["img10.jpg", "img1.png", "Zeta.webp", "alpha.HEIC"]);
}

#[test]
fn neighbors_never_repeat_in_small_folders() {
    let dir = tempfile::tempdir().unwrap();
    let a = touch(dir.path(), "a.jpg");
    touch(dir.path(), "b.jpg");
    let nav = FolderNav::open(&a).unwrap();
    assert_eq!(nav.neighbors(3).len(), 1);

    let solo_dir = tempfile::tempdir().unwrap();
    let solo = touch(solo_dir.path(), "solo.png");
    assert!(FolderNav::open(&solo).unwrap().neighbors(2).is_empty());
}

#[test]
fn videos_only_see_videos() {
    let (dir, _) = setup();
    touch(dir.path(), "b.mkv");
    let nav = FolderNav::open(&dir.path().join("clip.mp4")).unwrap();
    assert_eq!(names(&nav), ["b.mkv", "clip.mp4"]);
}

#[test]
fn remove_keeps_a_valid_position() {
    let (_dir, current) = setup();
    let mut nav = FolderNav::open(&current).unwrap();
    nav.remove(&current);
    assert_eq!(nav.len(), 4);
    assert!(nav.current().unwrap().ends_with("img10.jpg"), "on passe au suivant, comme Photos");

    nav.last();
    let last = nav.current().unwrap().to_path_buf();
    nav.remove(&last);
    assert!(nav.current().unwrap().ends_with("img10.jpg"), "on recule quand on supprime le dernier");
}

#[test]
fn refresh_picks_up_new_files_and_keeps_current() {
    let (dir, current) = setup();
    let mut nav = FolderNav::open(&current).unwrap();
    touch(dir.path(), "img3.jpg");
    nav.refresh().unwrap();
    assert_eq!(nav.len(), 6);
    assert_eq!(nav.current(), Some(current.as_path()));
    assert!(nav.next().unwrap().ends_with("img3.jpg"));
}

#[test]
fn missing_current_file_is_still_navigable() {
    let (dir, _) = setup();
    let ghost = dir.path().join("img5.jpg");
    let nav = FolderNav::open(&ghost).unwrap();
    assert_eq!(nav.current(), Some(ghost.as_path()));
    assert_eq!(nav.len(), 6);
}

#[test]
fn list_dir_filters_by_kind() {
    let (dir, _) = setup();
    assert_eq!(list_dir(dir.path(), Some(MediaKind::Video)).unwrap().len(), 1);
    assert_eq!(list_dir(dir.path(), None).unwrap().len(), 6);
}
