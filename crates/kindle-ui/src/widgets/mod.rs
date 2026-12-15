//! Widgets sur mesure.

pub mod histogram;
pub mod media_canvas;
pub mod seek_bar;
pub mod toggle;

pub use histogram::histogram;
pub use media_canvas::{CanvasEvent, MediaCanvas, Source, View, ViewInfo, Zoom};
pub use seek_bar::{seek_bar, Hover};
pub use toggle::toggle;
