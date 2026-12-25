//! Halcyon Control's LCD layouts, drawn without a browser: the format (model), fonts, and drawing.
//! Nothing here depends on Windows, so the same code can draw layouts on Linux.

pub mod draw;
pub mod effects;
pub mod fonts;
pub mod json;
pub mod model;
pub mod svg;

pub use draw::{Clock, Drawn, Fit, Media, NoMedia, Renderer};
pub use fonts::Fonts;
pub use model::Layout;
pub use tiny_skia::Pixmap;
/// For drawing outside layouts in the same way.
pub use tiny_skia;
#[cfg(test)]
mod tests;
