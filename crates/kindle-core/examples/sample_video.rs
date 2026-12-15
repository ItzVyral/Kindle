//! Génère une courte vidéo de test (mire + bip, chapitres, sous-titres) avec
//! libmpv, sans autre outil :
//!
//! ```text
//! cargo run -p kindle-core --example sample_video -- sortie.mkv [secondes]
//! ```
//!
//! Écrit aussi `sortie.srt` à côté, pour tester les sous-titres externes.

use kindle_core::video::mpv::{Mpv, MPV_EVENT_END_FILE, MPV_EVENT_SHUTDOWN};
use std::fmt::Write as _;

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let out = args.next().ok_or("usage : sample_video <sortie.mkv> [secondes]")?;
    let secs: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(30);

    let mpv = Mpv::create()?;
    for (k, v) in [
        ("o", out.as_str()),
        ("of", "matroska"),
        ("ovc", "libx264"),
        ("ovcopts", "preset=veryfast,crf=23"),
        ("oac", "aac"),
        ("vo", "lavc"),
        ("ao", "lavc"),
        ("terminal", "no"),
    ] {
        mpv.set_option(k, v)?;
    }
    mpv.initialize()?;
    let video = format!("av://lavfi:testsrc2=size=1280x720:rate=30:duration={secs}");
    let audio = format!("av://lavfi:sine=frequency=440:beep_factor=4:duration={secs}");
    mpv.command(&["loadfile", &video, "replace", "-1", &format!("audio-file={audio}")])?;

    loop {
        let ev = mpv.wait_event(5.0);
        if ev.event_id == MPV_EVENT_END_FILE || ev.event_id == MPV_EVENT_SHUTDOWN {
            break;
        }
    }
    drop(mpv);

    // Sous-titres externes : une ligne toutes les 5 secondes.
    let mut srt = String::new();
    let ts = |s: u32| format!("00:{:02}:{:02},000", s / 60, s % 60);
    for (i, start) in (0..secs).step_by(5).enumerate() {
        let _ = write!(srt, "{}\n{} --> {}\nSous-titre de test n° {}\n\n", i + 1, ts(start), ts((start + 4).min(secs)), i + 1);
    }
    let srt_path = std::path::Path::new(&out).with_extension("srt");
    std::fs::write(&srt_path, srt).map_err(|e| e.to_string())?;
    println!("écrit {out} et {}", srt_path.display());
    Ok(())
}
