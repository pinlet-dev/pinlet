use pinlet_core::{
    image::CpuImage,
    widget::{WidgetId, WidgetState},
};
use thiserror::Error;

pub use pinlet_core::controller::{SelectionRequest, WidgetPatch};

#[derive(Clone, Debug)]
pub struct WidgetWindowSpec {
    pub state: WidgetState,
    pub initial_image: Option<CpuImage>,
    pub wheel_opacity_step: f32,
}

#[derive(Error, Debug)]
pub enum OverlayError {
    #[error("gpu device unavailable: {0}")]
    Gpu(String),
    #[error("window creation failed: {0}")]
    Window(String),
    #[error("selection already active")]
    Busy,
}

/// Owns overlay and widget windows. Interaction results are delivered through the event sink.
/// Backends use the core hit test and convert its result to the platform's native input codes.
pub trait WindowOverlayEngine {
    /// Opens selection on the UI thread. Returns an error if already active or creation fails.
    fn begin_selection(&mut self, req: SelectionRequest) -> Result<(), OverlayError>;

    /// Cancels selection on the UI thread. An inactive selection is harmless.
    /// The backend releases its resources and handles cleanup failures.
    fn cancel_selection(&mut self);

    /// Creates a widget window on the UI thread. Returns a window or GPU creation error.
    fn create_widget(&mut self, spec: WidgetWindowSpec) -> Result<(), OverlayError>;

    /// Applies a window update on the UI thread. A missing window is harmless.
    /// An implementation reports backend failures through its event or diagnostic path.
    fn apply_patch(&mut self, id: WidgetId, patch: WidgetPatch);

    /// Releases a widget window on the UI thread. Missing windows are harmless, and cleanup failures are handled internally.
    fn destroy_widget(&mut self, id: WidgetId);

    /// Reads the widget pixels on the UI thread. Returns an error if the widget or its frame cannot be read.
    fn read_widget_image(&mut self, id: WidgetId) -> Result<CpuImage, OverlayError>;

    /// Lists existing widget window IDs on the UI thread. Infallible.
    fn widget_ids(&self) -> Vec<WidgetId>;
}
