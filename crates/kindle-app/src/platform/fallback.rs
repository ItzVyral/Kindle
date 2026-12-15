//! Implémentations neutres hors Windows.

use super::CaptionLayout;
use kindle_core::settings::Backdrop;
use std::path::Path;

pub fn init_main_window(_raw: u64) {}
pub fn init_pip_window(_raw: u64) {}
pub fn set_caption_layout(_layout: CaptionLayout) {}
pub fn set_backdrop(_raw: u64, _backdrop: Backdrop) {}

pub fn set_wallpaper(_path: &Path) -> Result<(), String> {
    Err("non pris en charge sur cette plateforme".into())
}

pub fn reveal_in_file_manager(path: &Path) {
    let target = path.parent().unwrap_or(path);
    let _ = open::that_detached(target);
}

pub fn register_default_player() -> Result<(), String> {
    Err("non pris en charge sur cette plateforme".into())
}

pub fn unregister_default_player() -> Result<(), String> {
    Ok(())
}

pub fn open_default_apps_settings() {}

pub fn set_autostart(_enabled: bool) -> Result<(), String> {
    Err("non pris en charge sur cette plateforme".into())
}

pub fn autostart_enabled() -> bool {
    false
}

pub fn wallpaper_path() -> Option<std::path::PathBuf> {
    None
}

pub fn window_rect(_raw: u64) -> Option<(i32, i32, i32, i32)> {
    None
}

pub fn monitor_rect(_raw: u64) -> Option<(i32, i32, i32, i32)> {
    None
}
