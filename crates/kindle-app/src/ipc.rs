//! Instance unique via un socket local nommé (tube nommé sous Windows,
//! socket abstrait/Unix ailleurs) : le second lancement transmet ses
//! chemins à la première fenêtre puis quitte.
//!
//! Protocole : une ligne UTF-8 par chemin, ligne vide = « montre-toi ».

use crate::app::Message;
use interprocess::local_socket::{prelude::*, GenericNamespaced, ListenerOptions, Stream, ToNsName};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

const NAME: &str = "app.itzvyral.kindle.instance";

pub enum Claim {
    /// Une autre instance a reçu les chemins.
    Forwarded,
    /// Nous sommes l'instance principale ; le serveur est à démarrer.
    Primary(Server),
}

pub struct Server {
    listener: interprocess::local_socket::Listener,
}

fn socket_name() -> std::io::Result<interprocess::local_socket::Name<'static>> {
    // Un nom par utilisateur : deux sessions Windows ne se mélangent pas.
    let user = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default();
    let name = format!("{NAME}.{}", user.to_lowercase().replace(|c: char| !c.is_ascii_alphanumeric(), "_"));
    name.to_ns_name::<GenericNamespaced>().map(|n| n.into_owned())
}

pub fn claim_or_forward(paths: &[PathBuf]) -> Claim {
    let Ok(name) = socket_name() else { return Claim::Forwarded };
    if let Ok(mut stream) = Stream::connect(name.clone()) {
        let mut payload = String::new();
        for p in paths {
            payload.push_str(&p.to_string_lossy());
            payload.push('\n');
        }
        payload.push('\n');
        if stream.write_all(payload.as_bytes()).is_ok() {
            log::info!("instance existante : {} chemin(s) transmis", paths.len());
            return Claim::Forwarded;
        }
    }
    match ListenerOptions::new().name(name).create_sync() {
        Ok(listener) => Claim::Primary(Server { listener }),
        Err(e) => {
            // Impossible de devenir serveur (droits, nom occupé) : on démarre quand même.
            log::warn!("instance unique indisponible : {e}");
            Claim::Primary(Server::dummy())
        }
    }
}

impl Server {
    fn dummy() -> Self {
        // Écouteur sur un nom aléatoire : ne recevra jamais rien.
        let name = format!("{NAME}.fallback.{}", std::process::id());
        let listener = ListenerOptions::new()
            .name(name.to_ns_name::<GenericNamespaced>().expect("nom valide"))
            .create_sync()
            .expect("écouteur de secours");
        Self { listener }
    }

    /// Lance le thread d'écoute : chaque connexion devient un `Message::Ipc`.
    pub fn spawn(self) {
        std::thread::Builder::new()
            .name("kindle-ipc".into())
            .spawn(move || {
                for conn in self.listener.incoming() {
                    let Ok(conn) = conn else { continue };
                    let mut paths = Vec::new();
                    for line in BufReader::new(conn).lines() {
                        match line {
                            Ok(l) if l.is_empty() => break,
                            Ok(l) => paths.push(PathBuf::from(l)),
                            Err(_) => break,
                        }
                    }
                    crate::bus::send(Message::Ipc(paths));
                }
            })
            .expect("thread IPC");
    }
}
