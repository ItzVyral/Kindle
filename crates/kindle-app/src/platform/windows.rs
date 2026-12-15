//! Windows 10/11.
//!
//! * Barre de titre intégrée : la zone non cliente du haut est absorbée par
//!   la zone cliente (WM_NCCALCSIZE) tout en gardant les bordures de
//!   redimensionnement, l'ombre DWM et les coins arrondis de Windows 11.
//!   WM_NCHITTEST renvoie HTCAPTION sur les zones vides (glisser, double-clic,
//!   Aero Snap, menu système) et HTMAXBUTTON sur le bouton agrandir : c'est
//!   ce qui déclenche les dispositions d'ancrage (Snap Layouts).
//! * Mode sombre DWM, couleur de bordure, matériau Mica/Acrylic.
//! * Associations de fichiers (HKCU, sans droits administrateur), démarrage
//!   avec Windows, fond d'écran, « Afficher dans l'Explorateur ».

use super::CaptionLayout;
use crate::app::Message;
use kindle_core::settings::Backdrop;
use parking_lot::Mutex;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::{DefSubclassProc, SHChangeNotify, SetWindowSubclass, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowRect, IsZoomed, SetWindowPos, ShowWindow, SystemParametersInfoW, HTCAPTION, HTCLIENT,
    HTMAXBUTTON, HTTOP, NCCALCSIZE_PARAMS, SM_CXPADDEDBORDER, SM_CYFRAME, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
    SPI_GETDESKWALLPAPER, SPI_SETDESKWALLPAPER, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_MAXIMIZE,
    SW_RESTORE, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE,
    WM_NCMOUSEMOVE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static MAX_HOVER: AtomicBool = AtomicBool::new(false);
static LAYOUT: Mutex<CaptionLayout> = Mutex::new(CaptionLayout {
    height: 48.0,
    button_width: 42.0,
    right_margin: 12.0,
    no_drag: [(0.0, 0.0); 2],
});

fn hwnd(raw: u64) -> HWND {
    HWND(raw as isize as *mut c_void)
}



fn wide_path(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn colorref(hex: u32) -> COLORREF {
    // 0x00BBGGRR
    let (r, g, b) = ((hex >> 16) & 0xff, (hex >> 8) & 0xff, hex & 0xff);
    COLORREF(r | (g << 8) | (b << 16))
}

unsafe fn set_attr<T>(h: HWND, attr: DWMWINDOWATTRIBUTE, value: &T) {
    let _ = DwmSetWindowAttribute(h, attr, value as *const T as *const c_void, std::mem::size_of::<T>() as u32);
}

/// Prépare la fenêtre principale : barre de titre intégrée et thème sombre.
pub fn init_main_window(raw: u64) {
    let h = hwnd(raw);
    MAIN_HWND.store(raw as isize, Ordering::Relaxed);
    unsafe {
        set_attr(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &BOOL(1));
        // Bordure et légende aux couleurs de la surface : pas de liseré clair.
        set_attr(h, DWMWA_BORDER_COLOR, &colorref(0x1B1E26));
        set_attr(h, DWMWA_CAPTION_COLOR, &colorref(0x1B1E26));
        let _ = SetWindowSubclass(h, Some(subclass_proc), 0x4B49, 0);
        // Force un nouveau WM_NCCALCSIZE avec notre sous-classement actif.
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
    }
}

/// Fenêtre Picture-in-Picture : thème sombre et coins arrondis Windows 11.
pub fn init_pip_window(raw: u64) {
    let h = hwnd(raw);
    unsafe {
        set_attr(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &BOOL(1));
        // DWMWCP_ROUND = 2
        set_attr(h, DWMWA_WINDOW_CORNER_PREFERENCE, &2i32);
        set_attr(h, DWMWA_BORDER_COLOR, &colorref(0x2A2F3A));
    }
}

/// Matériau de fond DWM (Windows 11 22H2+). Sans effet ailleurs.
pub fn set_backdrop(raw: u64, backdrop: Backdrop) {
    let value: i32 = match backdrop {
        Backdrop::Opaque => 1,
        Backdrop::Mica => 2,
        Backdrop::Acrylic => 3,
    };
    unsafe {
        set_attr(hwnd(raw), DWMWA_SYSTEMBACKDROP_TYPE, &value);
        let margins = MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 0, cyBottomHeight: 0 };
        let _ = windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea(hwnd(raw), &margins);
    }
}

pub fn set_caption_layout(layout: CaptionLayout) {
    *LAYOUT.lock() = layout;
}

fn frame_thickness(h: HWND) -> i32 {
    unsafe {
        let dpi = GetDpiForWindow(h);
        GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}

fn set_max_hover(hovered: bool) {
    if MAX_HOVER.swap(hovered, Ordering::Relaxed) != hovered {
        crate::bus::send(Message::MaxButtonHover(hovered));
    }
}

unsafe extern "system" fn subclass_proc(
    h: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        WM_NCCALCSIZE if wparam.0 != 0 => {
            let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
            let top = params.rgrc[0].top;
            let result = DefSubclassProc(h, msg, wparam, lparam);
            // On retire la légende mais on garde les bordures latérales et basse.
            params.rgrc[0].top = top;
            if IsZoomed(h).as_bool() {
                params.rgrc[0].top += frame_thickness(h);
            }
            result
        }
        WM_NCHITTEST => {
            let hit = DefSubclassProc(h, msg, wparam, lparam);
            if hit.0 as u32 != HTCLIENT {
                return hit;
            }
            let layout = *LAYOUT.lock();
            if layout.height <= 0.0 {
                return hit;
            }
            let mut pt = POINT { x: (lparam.0 & 0xffff) as i16 as i32, y: ((lparam.0 >> 16) & 0xffff) as i16 as i32 };
            let _ = ScreenToClient(h, &mut pt);
            let scale = GetDpiForWindow(h) as f32 / 96.0;
            let mut rc = RECT::default();
            let _ = GetClientRect(h, &mut rc);
            let maximized = IsZoomed(h).as_bool();
            if !maximized && pt.y < frame_thickness(h) {
                return LRESULT(HTTOP as isize);
            }
            let (x, y) = (pt.x as f32 / scale, pt.y as f32 / scale);
            let width = rc.right as f32 / scale;
            if y >= layout.height {
                return hit;
            }
            let right = width - layout.right_margin;
            let bw = layout.button_width;
            if x >= right - 2.0 * bw && x < right - bw {
                return LRESULT(HTMAXBUTTON as isize);
            }
            if x >= right - 3.0 * bw {
                return hit; // réduire / fermer : gérés par l'interface
            }
            if layout.no_drag.iter().any(|(nx, nw)| *nw > 0.0 && x >= *nx && x < nx + nw) {
                return hit;
            }
            LRESULT(HTCAPTION as isize)
        }
        WM_NCMOUSEMOVE => {
            let over_max = wparam.0 as u32 == HTMAXBUTTON;
            set_max_hover(over_max);
            if over_max {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_NONCLIENT,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            DefSubclassProc(h, msg, wparam, lparam)
        }
        WM_NCMOUSELEAVE => {
            set_max_hover(false);
            DefSubclassProc(h, msg, wparam, lparam)
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if wparam.0 as u32 == HTMAXBUTTON => LRESULT(0),
        WM_NCLBUTTONUP if wparam.0 as u32 == HTMAXBUTTON => {
            let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            LRESULT(0)
        }
        _ => DefSubclassProc(h, msg, wparam, lparam),
    }
}

/// Rectangle de la fenêtre (gauche, haut, droite, bas) en pixels écran.
pub fn window_rect(raw: u64) -> Option<(i32, i32, i32, i32)> {
    let mut rc = RECT::default();
    unsafe { GetWindowRect(hwnd(raw), &mut rc).ok()? };
    Some((rc.left, rc.top, rc.right, rc.bottom))
}

/// Rectangle de l'écran qui contient la fenêtre.
pub fn monitor_rect(raw: u64) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let mon = MonitorFromWindow(hwnd(raw), MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut info).as_bool() {
            return None;
        }
        let r = info.rcMonitor;
        Some((r.left, r.top, r.right, r.bottom))
    }
}

// ---- Fond d'écran ------------------------------------------------------------------

pub fn wallpaper_path() -> Option<PathBuf> {
    let mut buf = [0u16; 520];
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]);
    (!s.is_empty()).then(|| PathBuf::from(s)).filter(|p| p.exists())
}

pub fn set_wallpaper(path: &Path) -> Result<(), String> {
    // Windows ne lit que JPEG/PNG/BMP : les autres formats sont convertis.
    let ext = kindle_core::media::extension(path).unwrap_or_default();
    let target = if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "bmp") {
        path.to_path_buf()
    } else {
        let img = kindle_core::decode::decode_full(path).map_err(|e| e.to_string())?;
        let out = kindle_core::paths::data_dir().join("fond-d-ecran.jpg");
        image::DynamicImage::ImageRgba8(img).into_rgb8().save(&out).map_err(|e| e.to_string())?;
        out
    };
    let w = wide_path(&target);
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(w.as_ptr() as *mut c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .map_err(|e| e.message())
    }
}

pub fn reveal_in_file_manager(path: &Path) {
    let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", path.display())).spawn();
}

// ---- Associations de fichiers --------------------------------------------------------

const PROG_IMAGE: &str = "Kindle.Image";
const PROG_VIDEO: &str = "Kindle.Video";
const APP_KEY: &str = r"Software\ItzVyral\Kindle";

fn exe() -> Result<String, String> {
    std::env::current_exe()
        .map(crate::strip_verbatim)
        .map(|p| p.display().to_string())
        .map_err(|e| e.to_string())
}

/// Déclare Kindle comme lecteur pour toutes les extensions prises en charge
/// (dans HKCU : aucun droit administrateur requis). Windows 10/11 réservant
/// le choix final à l'utilisateur, on ouvre ensuite « Applications par défaut ».
pub fn register_default_player() -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let exe = exe()?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let classes = hkcu.create_subkey(r"Software\Classes").map_err(|e| e.to_string())?.0;
    let e = |r: std::io::Result<()>| r.map_err(|e| e.to_string());

    for (prog, label, icon_index) in [(PROG_IMAGE, "Image Kindle", 0), (PROG_VIDEO, "Vidéo Kindle", 0)] {
        let (key, _) = classes.create_subkey(prog).map_err(|e| e.to_string())?;
        e(key.set_value("", &label))?;
        e(key.set_value("FriendlyTypeName", &label))?;
        let (icon, _) = key.create_subkey("DefaultIcon").map_err(|e| e.to_string())?;
        e(icon.set_value("", &format!("\"{exe}\",{icon_index}")))?;
        let (cmd, _) = key.create_subkey(r"shell\open\command").map_err(|e| e.to_string())?;
        e(cmd.set_value("", &format!("\"{exe}\" \"%1\"")))?;
    }

    let (app, _) = classes.create_subkey(r"Applications\kindle.exe").map_err(|e| e.to_string())?;
    e(app.set_value("FriendlyAppName", &"Kindle"))?;
    let (cmd, _) = app.create_subkey(r"shell\open\command").map_err(|e| e.to_string())?;
    e(cmd.set_value("", &format!("\"{exe}\" \"%1\"")))?;
    let (supported, _) = app.create_subkey("SupportedTypes").map_err(|e| e.to_string())?;

    let (caps, _) = hkcu.create_subkey(format!(r"{APP_KEY}\Capabilities")).map_err(|e| e.to_string())?;
    e(caps.set_value("ApplicationName", &"Kindle"))?;
    e(caps.set_value("ApplicationDescription", &"Lecteur vidéo et visionneuse photo"))?;
    e(caps.set_value("ApplicationIcon", &format!("\"{exe}\",0")))?;
    let (assoc, _) = caps.create_subkey("FileAssociations").map_err(|e| e.to_string())?;

    let all = kindle_core::media::IMAGE_EXTENSIONS
        .iter()
        .map(|x| (x, PROG_IMAGE))
        .chain(kindle_core::media::VIDEO_EXTENSIONS.iter().map(|x| (x, PROG_VIDEO)));
    for (ext, prog) in all {
        let dot = format!(".{ext}");
        let (k, _) = classes.create_subkey(format!(r"{dot}\OpenWithProgids")).map_err(|e| e.to_string())?;
        e(k.set_value(prog, &""))?;
        e(supported.set_value(&dot, &""))?;
        e(assoc.set_value(&dot, &prog))?;
    }

    let (reg, _) = hkcu.create_subkey(r"Software\RegisteredApplications").map_err(|e| e.to_string())?;
    e(reg.set_value("Kindle", &format!(r"{APP_KEY}\Capabilities")))?;

    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

pub fn unregister_default_player() -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(classes) = hkcu.open_subkey_with_flags(r"Software\Classes", winreg::enums::KEY_ALL_ACCESS) {
        let _ = classes.delete_subkey_all(PROG_IMAGE);
        let _ = classes.delete_subkey_all(PROG_VIDEO);
        let _ = classes.delete_subkey_all(r"Applications\kindle.exe");
        let all = kindle_core::media::IMAGE_EXTENSIONS.iter().chain(kindle_core::media::VIDEO_EXTENSIONS);
        for ext in all {
            if let Ok(k) = classes.open_subkey_with_flags(format!(r".{ext}\OpenWithProgids"), winreg::enums::KEY_ALL_ACCESS) {
                let _ = k.delete_value(PROG_IMAGE);
                let _ = k.delete_value(PROG_VIDEO);
            }
        }
    }
    let _ = hkcu.delete_subkey_all(APP_KEY);
    if let Ok(reg) = hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", winreg::enums::KEY_ALL_ACCESS) {
        let _ = reg.delete_value("Kindle");
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

/// Ouvre la page « Applications par défaut » filtrée sur Kindle.
pub fn open_default_apps_settings() {
    let _ = open::that_detached("ms-settings:defaultapps?registeredAppUser=Kindle");
}

// ---- Démarrage avec Windows ---------------------------------------------------------------

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS};
    use winreg::RegKey;
    let run = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_ALL_ACCESS)
        .map_err(|e| e.to_string())?;
    if enabled {
        run.set_value("Kindle", &format!("\"{}\" --background", exe()?)).map_err(|e| e.to_string())
    } else {
        match run.delete_value("Kindle") {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

pub fn autostart_enabled() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>("Kindle"))
        .is_ok()
}
