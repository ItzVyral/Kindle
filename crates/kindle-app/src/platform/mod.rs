//! Intégration système. Windows est la cible prioritaire ; les autres
//! plateformes reçoivent des implémentations neutres (l'architecture reste
//! portable : il suffit d'ajouter un module `linux.rs` / `macos.rs`).

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(not(windows))]
mod fallback;
#[cfg(not(windows))]
pub use fallback::*;

pub mod media_keys;

/// Zones de la barre de titre transmises au test de survol natif.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaptionLayout {
    /// Hauteur de la barre de titre (px logiques) ; 0 = pas de barre (plein écran).
    pub height: f32,
    /// Largeur d'un bouton de fenêtre.
    pub button_width: f32,
    /// Marge à droite du groupe de boutons.
    pub right_margin: f32,
    /// Zones interactives (onglets…) où la fenêtre ne doit pas être déplacée :
    /// (x, largeur), en px logiques.
    pub no_drag: [(f32, f32); 2],
}

impl Default for CaptionLayout {
    fn default() -> Self {
        Self { height: 48.0, button_width: 42.0, right_margin: 12.0, no_drag: [(0.0, 0.0); 2] }
    }
}
