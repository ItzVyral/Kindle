//! Kindle — lecteur vidéo et visionneuse photo natifs, 100 % Rust.
//!
//! Démarrage : journal → arguments → instance unique (si une fenêtre Kindle
//! est déjà ouverte, on lui transmet les fichiers et on quitte) → thème →
//! boucle iced (daemon multi-fenêtres : fenêtre principale + PiP).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bus;
mod chrome;
mod glass;
mod ipc;
mod jobs;
mod logger;
mod platform;
mod screens;
mod shortcuts;
mod tabs;
mod thumbs;
mod ui;

use std::path::PathBuf;

/// Options de la ligne de commande.
#[derive(Debug, Clone, Default)]
pub struct Args {
    pub paths: Vec<PathBuf>,
    /// Démarrage avec Windows : fenêtre cachée, prête à ouvrir instantanément.
    pub background: bool,
    /// Ouvert depuis rustyfiles (`--from rustyfiles`) : pour les statistiques
    /// de session et le retour au dossier d'origine.
    pub from: Option<String>,
    pub new_instance: bool,
    /// `--library <dossier>` : ajoute le dossier à la bibliothèque et l'affiche.
    pub library: Option<PathBuf>,
}

impl Args {
    fn parse() -> Self {
        let mut args = Args::default();
        let mut it = std::env::args_os().skip(1);
        while let Some(a) = it.next() {
            match a.to_str() {
                Some("--background") | Some("--minimized") => args.background = true,
                Some("--new-instance") => args.new_instance = true,
                Some("--library") => {
                    args.library = it.next().map(PathBuf::from).map(|p| std::fs::canonicalize(&p).map(strip_verbatim).unwrap_or(p));
                }
                Some("--from") => args.from = it.next().and_then(|s| s.into_string().ok()),
                Some(s) if s.starts_with("--") => log::warn!("option inconnue : {s}"),
                _ => {
                    let p = PathBuf::from(&a);
                    let p = std::fs::canonicalize(&p).map(strip_verbatim).unwrap_or(p);
                    args.paths.push(p);
                }
            }
        }
        args
    }
}

/// `\\?\C:\…` → `C:\…` (plus lisible, et compris par mpv).
pub fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => p,
    }
}

fn main() -> iced::Result {
    let started = std::time::Instant::now();
    logger::init();
    let args = Args::parse();
    let settings = kindle_core::settings::Settings::load();

    // Instance unique : on confie les fichiers à la fenêtre existante.
    let server = if settings.single_instance && !args.new_instance {
        match ipc::claim_or_forward(&args.paths) {
            ipc::Claim::Forwarded => return Ok(()),
            ipc::Claim::Primary(server) => Some(server),
        }
    } else {
        None
    };

    let tokens = kindle_core::theme::load();
    kindle_ui::theme::init_fonts(&tokens);
    kindle_ui::theme::set_tokens(tokens);
    kindle_ui::anim::set_reduced_motion(settings.reduce_motion);

    log::info!("démarrage préparé en {:?}", started.elapsed());
    app::run(args, settings, server, started)
}
