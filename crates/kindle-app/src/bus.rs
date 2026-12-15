//! Canal unique des threads de travail vers l'interface.
//!
//! mpv, le thread d'instance unique, SMTC et les générateurs de miniatures
//! vivent hors de la boucle iced ; ils postent ici des messages que la
//! souscription [`subscription`] réinjecte dans `update`.

use crate::app::Message;
use iced::futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use iced::Subscription;
use parking_lot::Mutex;
use std::sync::OnceLock;

struct Bus {
    tx: UnboundedSender<Message>,
    rx: Mutex<Option<UnboundedReceiver<Message>>>,
}

fn bus() -> &'static Bus {
    static BUS: OnceLock<Bus> = OnceLock::new();
    BUS.get_or_init(|| {
        let (tx, rx) = unbounded();
        Bus { tx, rx: Mutex::new(Some(rx)) }
    })
}

/// Envoie un message à l'interface depuis n'importe quel thread.
pub fn send(msg: Message) {
    let _ = bus().tx.unbounded_send(msg);
}

fn stream() -> UnboundedReceiver<Message> {
    bus().rx.lock().take().unwrap_or_else(|| {
        // Ne devrait pas arriver : la souscription est unique et persistante.
        let (_tx, rx) = unbounded();
        rx
    })
}

pub fn subscription() -> Subscription<Message> {
    Subscription::run(stream)
}
