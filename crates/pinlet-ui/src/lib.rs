//! Platform-independent Pinlet user interface.

#![forbid(unsafe_code)]

pub mod easing;
pub mod input;
pub mod kit;
pub mod painter;
pub mod settings;
pub mod theme;
pub mod timeline;

pub use easing::Easing;
pub use input::{UiCursor, UiInput, UiResponse};
pub use painter::{Brush, Color, Painter, PointF, RectF, TextAlign, TextStyle};
pub use settings::{SettingsChange, SettingsUi};
pub use theme::Theme;
pub use timeline::{Keyframe, Timeline};

#[cfg(test)]
mod test_support;
