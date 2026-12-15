//! Journal minimal : stderr en développement, fichier `kindle.log` dans le
//! dossier de données (tronqué à chaque démarrage) sinon.

use log::{Level, LevelFilter, Metadata, Record};
use parking_lot::Mutex;
use std::io::Write;

struct Logger {
    file: Mutex<Option<std::fs::File>>,
    level: LevelFilter,
}

impl log::Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= self.level
            && (metadata.target().starts_with("kindle") || metadata.level() <= Level::Warn)
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!("[{:<5}] {}: {}\n", record.level(), record.target(), record.args());
        if cfg!(debug_assertions) {
            eprint!("{line}");
        }
        if let Some(f) = self.file.lock().as_mut() {
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Some(f) = self.file.lock().as_mut() {
            let _ = f.flush();
        }
    }
}

pub fn init() {
    let level = match std::env::var("KINDLE_LOG").as_deref() {
        Ok("trace") => LevelFilter::Trace,
        Ok("debug") => LevelFilter::Debug,
        Ok("warn") => LevelFilter::Warn,
        _ => LevelFilter::Info,
    };
    let file = std::fs::File::create(kindle_core::paths::data_dir().join("kindle.log")).ok();
    let logger = Box::leak(Box::new(Logger { file: Mutex::new(file), level }));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(level);
    }
}
