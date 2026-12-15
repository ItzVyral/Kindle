//! Fenêtre Picture-in-Picture : toujours au premier plan, sans cadre,
//! coins arrondis ; glisser la vidéo déplace la fenêtre, double-clic pour
//! revenir à la fenêtre principale.

use crate::app::App;
use crate::ui::El;

pub fn view(app: &App) -> El<'_> {
    super::video::pip_view(app)
}
