//! Pure drag selection and HUD placement in physical pixels.

pub mod drag;
pub mod hud;

pub use crate::ocr::CaptureMode;
pub use drag::{DragTracker, DEFAULT_MIN_SELECTION_PX};
pub use hud::{format_selection, hint_line, place_hud, HUD_GAP_DIP, SELECTION_HINT};
