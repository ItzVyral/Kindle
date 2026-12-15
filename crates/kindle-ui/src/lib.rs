//! # kindle-ui
//!
//! Briques d'interface réutilisables, indépendantes des écrans de l'app :
//!
//! * [`theme`] : palette et polices dérivées des tokens TOML, rechargeables à chaud ;
//! * [`icons`] : icônes SVG des maquettes (rendues par resvg via iced) ;
//! * [`style`] : styles des boutons, conteneurs, champs, curseurs… ;
//! * [`widgets`] : interrupteur pilule animé, toile média GPU (photos et
//!   vidéo, zoom/pan/rotation/réglages en shader WGSL), histogramme.

pub mod anim;
pub mod icons;
pub mod style;
pub mod theme;
pub mod widgets;

pub use icons::Icon;
pub use theme::{palette, Palette};
