//! Liaison minimale à l'API client de libmpv, chargée dynamiquement.
//!
//! Charger `libmpv-2.dll` à l'exécution (plutôt que de lier `mpv.lib`)
//! permet de compiler sans SDK mpv et de démarrer même si la bibliothèque
//! est absente : seules les fonctions vidéo sont alors désactivées.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pub type mpv_handle = c_void;
pub type mpv_render_context = c_void;

pub const MPV_FORMAT_NONE: c_int = 0;
pub const MPV_FORMAT_STRING: c_int = 1;
pub const MPV_FORMAT_FLAG: c_int = 3;
pub const MPV_FORMAT_INT64: c_int = 4;
pub const MPV_FORMAT_DOUBLE: c_int = 5;

pub const MPV_EVENT_NONE: c_int = 0;
pub const MPV_EVENT_SHUTDOWN: c_int = 1;
pub const MPV_EVENT_LOG_MESSAGE: c_int = 2;
pub const MPV_EVENT_START_FILE: c_int = 6;
pub const MPV_EVENT_END_FILE: c_int = 7;
pub const MPV_EVENT_FILE_LOADED: c_int = 8;
pub const MPV_EVENT_VIDEO_RECONFIG: c_int = 17;
pub const MPV_EVENT_SEEK: c_int = 20;
pub const MPV_EVENT_PLAYBACK_RESTART: c_int = 21;
pub const MPV_EVENT_PROPERTY_CHANGE: c_int = 22;

pub const MPV_END_FILE_REASON_EOF: c_int = 0;
pub const MPV_END_FILE_REASON_ERROR: c_int = 4;

pub const MPV_RENDER_PARAM_INVALID: c_int = 0;
pub const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
pub const MPV_RENDER_PARAM_SW_SIZE: c_int = 17;
pub const MPV_RENDER_PARAM_SW_FORMAT: c_int = 18;
pub const MPV_RENDER_PARAM_SW_STRIDE: c_int = 19;
pub const MPV_RENDER_PARAM_SW_POINTER: c_int = 20;
pub const MPV_RENDER_UPDATE_FRAME: u64 = 1;

#[repr(C)]
pub struct mpv_event {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct mpv_event_property {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct mpv_event_end_file {
    pub reason: c_int,
    pub error: c_int,
}

#[repr(C)]
pub struct mpv_event_log_message {
    pub prefix: *const c_char,
    pub level: *const c_char,
    pub text: *const c_char,
}

#[repr(C)]
pub struct mpv_render_param {
    pub kind: c_int,
    pub data: *mut c_void,
}

type UpdateCb = unsafe extern "C" fn(*mut c_void);

macro_rules! mpv_fns {
    ($($name:ident : fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        pub struct Fns {
            $(pub $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }
        impl Fns {
            unsafe fn load(lib: &libloading::Library) -> Result<Self, String> {
                Ok(Self {
                    $($name: *lib
                        .get::<unsafe extern "C" fn($($arg),*) $(-> $ret)?>(concat!(stringify!($name), "\0").as_bytes())
                        .map_err(|e| format!("symbole {} absent : {e}", stringify!($name)))?,)*
                })
            }
        }
    };
}

mpv_fns! {
    mpv_client_api_version: fn() -> u64;
    mpv_error_string: fn(c_int) -> *const c_char;
    mpv_free: fn(*mut c_void);
    mpv_create: fn() -> *mut mpv_handle;
    mpv_initialize: fn(*mut mpv_handle) -> c_int;
    mpv_terminate_destroy: fn(*mut mpv_handle);
    mpv_set_option_string: fn(*mut mpv_handle, *const c_char, *const c_char) -> c_int;
    mpv_command: fn(*mut mpv_handle, *mut *const c_char) -> c_int;
    mpv_command_async: fn(*mut mpv_handle, u64, *mut *const c_char) -> c_int;
    mpv_set_property: fn(*mut mpv_handle, *const c_char, c_int, *mut c_void) -> c_int;
    mpv_set_property_string: fn(*mut mpv_handle, *const c_char, *const c_char) -> c_int;
    mpv_get_property: fn(*mut mpv_handle, *const c_char, c_int, *mut c_void) -> c_int;
    mpv_get_property_string: fn(*mut mpv_handle, *const c_char) -> *mut c_char;
    mpv_observe_property: fn(*mut mpv_handle, u64, *const c_char, c_int) -> c_int;
    mpv_request_log_messages: fn(*mut mpv_handle, *const c_char) -> c_int;
    mpv_wait_event: fn(*mut mpv_handle, f64) -> *mut mpv_event;
    mpv_wakeup: fn(*mut mpv_handle);
    mpv_render_context_create: fn(*mut *mut mpv_render_context, *mut mpv_handle, *mut mpv_render_param) -> c_int;
    mpv_render_context_set_update_callback: fn(*mut mpv_render_context, Option<UpdateCb>, *mut c_void);
    mpv_render_context_update: fn(*mut mpv_render_context) -> u64;
    mpv_render_context_render: fn(*mut mpv_render_context, *mut mpv_render_param) -> c_int;
    mpv_render_context_free: fn(*mut mpv_render_context);
}

pub struct MpvLib {
    pub fns: Fns,
    pub path: PathBuf,
    _lib: libloading::Library,
}

/// Noms de fichier essayés, par plateforme.
fn candidate_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["libmpv-2.dll", "mpv-2.dll", "mpv-1.dll"]
    } else if cfg!(target_os = "macos") {
        &["libmpv.2.dylib", "libmpv.dylib"]
    } else {
        &["libmpv.so.2", "libmpv.so.1", "libmpv.so"]
    }
}

fn candidate_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("KINDLE_LIBMPV") {
        out.push(PathBuf::from(p));
    }
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
    for name in candidate_names() {
        if let Some(dir) = &exe_dir {
            out.push(dir.join(name));
            out.push(dir.join("mpv").join(name));
            // Développement : `cargo run` depuis target/debug ou target/release.
            out.push(dir.join("../../vendor/mpv").join(name));
        }
        out.push(PathBuf::from(name));
    }
    out
}

/// Charge libmpv une seule fois pour tout le processus.
pub fn library() -> Result<Arc<MpvLib>, String> {
    static LIB: OnceLock<Result<Arc<MpvLib>, String>> = OnceLock::new();
    LIB.get_or_init(|| {
        let mut errors = Vec::new();
        for path in candidate_paths() {
            if path.components().count() > 1 && !path.exists() {
                continue;
            }
            match unsafe { libloading::Library::new(&path) } {
                Ok(lib) => {
                    let fns = unsafe { Fns::load(&lib) }?;
                    let version = unsafe { (fns.mpv_client_api_version)() };
                    log::info!("libmpv chargée : {} (API {}.{})", path.display(), version >> 16, version & 0xffff);
                    return Ok(Arc::new(MpvLib { fns, path, _lib: lib }));
                }
                Err(e) => errors.push(format!("{} : {e}", path.display())),
            }
        }
        Err(format!(
            "libmpv introuvable. Placez libmpv-2.dll à côté de kindle.exe (ou définissez KINDLE_LIBMPV).\n{}",
            errors.join("\n")
        ))
    })
    .clone()
}

pub fn is_available() -> bool {
    library().is_ok()
}

/// Poignée mpv. L'API client de mpv est utilisable depuis n'importe quel thread.
pub struct Mpv {
    pub lib: Arc<MpvLib>,
    pub handle: *mut mpv_handle,
}

unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

impl Mpv {
    /// Crée une instance non initialisée (les options se règlent avant `initialize`).
    pub fn create() -> Result<Self, String> {
        let lib = library()?;
        let handle = unsafe { (lib.fns.mpv_create)() };
        if handle.is_null() {
            return Err("mpv_create a échoué".into());
        }
        Ok(Self { lib, handle })
    }

    fn check(&self, code: c_int) -> Result<(), String> {
        if code >= 0 {
            Ok(())
        } else {
            let msg = unsafe { CStr::from_ptr((self.lib.fns.mpv_error_string)(code)) };
            Err(msg.to_string_lossy().into_owned())
        }
    }

    pub fn set_option(&self, name: &str, value: &str) -> Result<(), String> {
        let (n, v) = (cstr(name), cstr(value));
        self.check(unsafe { (self.lib.fns.mpv_set_option_string)(self.handle, n.as_ptr(), v.as_ptr()) })
    }

    pub fn initialize(&self) -> Result<(), String> {
        self.check(unsafe { (self.lib.fns.mpv_initialize)(self.handle) })
    }

    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        let owned: Vec<CString> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        self.check(unsafe { (self.lib.fns.mpv_command)(self.handle, ptrs.as_mut_ptr()) })
    }

    /// Commande non bloquante (les recherches pendant un glissement, par ex.).
    pub fn command_async(&self, args: &[&str]) -> Result<(), String> {
        let owned: Vec<CString> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        self.check(unsafe { (self.lib.fns.mpv_command_async)(self.handle, 0, ptrs.as_mut_ptr()) })
    }

    pub fn set_str(&self, name: &str, value: &str) -> Result<(), String> {
        let (n, v) = (cstr(name), cstr(value));
        self.check(unsafe { (self.lib.fns.mpv_set_property_string)(self.handle, n.as_ptr(), v.as_ptr()) })
    }

    pub fn set_f64(&self, name: &str, mut value: f64) -> Result<(), String> {
        let n = cstr(name);
        self.check(unsafe {
            (self.lib.fns.mpv_set_property)(self.handle, n.as_ptr(), MPV_FORMAT_DOUBLE, &mut value as *mut f64 as *mut c_void)
        })
    }

    pub fn set_flag(&self, name: &str, value: bool) -> Result<(), String> {
        let n = cstr(name);
        let mut v: c_int = value as c_int;
        self.check(unsafe {
            (self.lib.fns.mpv_set_property)(self.handle, n.as_ptr(), MPV_FORMAT_FLAG, &mut v as *mut c_int as *mut c_void)
        })
    }

    pub fn get_f64(&self, name: &str) -> Option<f64> {
        let n = cstr(name);
        let mut v = 0f64;
        let r = unsafe {
            (self.lib.fns.mpv_get_property)(self.handle, n.as_ptr(), MPV_FORMAT_DOUBLE, &mut v as *mut f64 as *mut c_void)
        };
        (r >= 0).then_some(v)
    }

    pub fn get_i64(&self, name: &str) -> Option<i64> {
        let n = cstr(name);
        let mut v = 0i64;
        let r = unsafe {
            (self.lib.fns.mpv_get_property)(self.handle, n.as_ptr(), MPV_FORMAT_INT64, &mut v as *mut i64 as *mut c_void)
        };
        (r >= 0).then_some(v)
    }

    pub fn get_flag(&self, name: &str) -> Option<bool> {
        let n = cstr(name);
        let mut v: c_int = 0;
        let r = unsafe {
            (self.lib.fns.mpv_get_property)(self.handle, n.as_ptr(), MPV_FORMAT_FLAG, &mut v as *mut c_int as *mut c_void)
        };
        (r >= 0).then_some(v != 0)
    }

    pub fn get_string(&self, name: &str) -> Option<String> {
        let n = cstr(name);
        unsafe {
            let p = (self.lib.fns.mpv_get_property_string)(self.handle, n.as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.lib.fns.mpv_free)(p as *mut c_void);
            Some(s)
        }
    }

    pub fn observe(&self, id: u64, name: &str, format: c_int) -> Result<(), String> {
        let n = cstr(name);
        self.check(unsafe { (self.lib.fns.mpv_observe_property)(self.handle, id, n.as_ptr(), format) })
    }

    pub fn request_log_messages(&self, level: &str) {
        let l = cstr(level);
        unsafe { (self.lib.fns.mpv_request_log_messages)(self.handle, l.as_ptr()) };
    }

    /// Attend un événement. Le pointeur renvoyé reste valide jusqu'au prochain appel.
    pub fn wait_event(&self, timeout: f64) -> &mpv_event {
        unsafe { &*(self.lib.fns.mpv_wait_event)(self.handle, timeout) }
    }

    pub fn wakeup(&self) {
        unsafe { (self.lib.fns.mpv_wakeup)(self.handle) }
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        unsafe { (self.lib.fns.mpv_terminate_destroy)(self.handle) }
    }
}

/// Contexte de rendu logiciel : mpv dessine directement dans notre tampon,
/// ensuite téléversé dans une texture wgpu par l'interface.
pub struct SwRenderer {
    lib: Arc<MpvLib>,
    ctx: *mut mpv_render_context,
}

unsafe impl Send for SwRenderer {}

impl SwRenderer {
    /// # Safety
    /// `user` doit rester valide tant que le `SwRenderer` existe.
    pub unsafe fn new(mpv: &Mpv, on_update: UpdateCb, user: *mut c_void) -> Result<Self, String> {
        let api = cstr("sw");
        let mut params = [
            mpv_render_param { kind: MPV_RENDER_PARAM_API_TYPE, data: api.as_ptr() as *mut c_void },
            mpv_render_param { kind: MPV_RENDER_PARAM_INVALID, data: std::ptr::null_mut() },
        ];
        let mut ctx: *mut mpv_render_context = std::ptr::null_mut();
        let r = (mpv.lib.fns.mpv_render_context_create)(&mut ctx, mpv.handle, params.as_mut_ptr());
        mpv.check(r)?;
        (mpv.lib.fns.mpv_render_context_set_update_callback)(ctx, Some(on_update), user);
        Ok(Self { lib: mpv.lib.clone(), ctx })
    }

    pub fn update(&self) -> u64 {
        unsafe { (self.lib.fns.mpv_render_context_update)(self.ctx) }
    }

    /// Rend l'image courante en RGB0 (`stride` multiple de 64 conseillé).
    pub fn render(&self, width: u32, height: u32, stride: usize, buf: &mut [u8]) -> bool {
        debug_assert!(buf.len() >= stride * height as usize);
        let mut size: [c_int; 2] = [width as c_int, height as c_int];
        let format = cstr("rgb0");
        let mut stride = stride;
        let mut params = [
            mpv_render_param { kind: MPV_RENDER_PARAM_SW_SIZE, data: size.as_mut_ptr() as *mut c_void },
            mpv_render_param { kind: MPV_RENDER_PARAM_SW_FORMAT, data: format.as_ptr() as *mut c_void },
            mpv_render_param { kind: MPV_RENDER_PARAM_SW_STRIDE, data: &mut stride as *mut usize as *mut c_void },
            mpv_render_param { kind: MPV_RENDER_PARAM_SW_POINTER, data: buf.as_mut_ptr() as *mut c_void },
            mpv_render_param { kind: MPV_RENDER_PARAM_INVALID, data: std::ptr::null_mut() },
        ];
        unsafe { (self.lib.fns.mpv_render_context_render)(self.ctx, params.as_mut_ptr()) >= 0 }
    }
}

impl Drop for SwRenderer {
    fn drop(&mut self) {
        unsafe {
            (self.lib.fns.mpv_render_context_set_update_callback)(self.ctx, None, std::ptr::null_mut());
            (self.lib.fns.mpv_render_context_free)(self.ctx);
        }
    }
}

/// Lit une chaîne C possiblement nulle.
pub(crate) unsafe fn opt_str(p: *const c_char) -> Option<String> {
    (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
}
