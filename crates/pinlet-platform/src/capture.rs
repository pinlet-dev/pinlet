use std::sync::Arc;

use pinlet_core::{
    geometry::{MonitorId, ScreenRect, VirtualDesktop},
    image::CpuImage,
};
use thiserror::Error;

pub use pinlet_core::controller::{CaptureSource, StreamId, StreamRequest};

use crate::{EventSink, PlatformCapabilities};

#[derive(Error, Debug, Clone)]
pub enum CaptureError {
    #[error("capture access lost ({0}); will retry")]
    AccessLost(String),
    #[error("capture not supported here: {0}")]
    Unsupported(String),
    #[error("device removed")]
    DeviceRemoved,
    #[error("invalid region")]
    InvalidRegion,
    #[error("platform error: {0}")]
    Platform(String),
}

/// Streams retain frame pixels and frame wakeups in the backend. Status changes use the event sink.
/// A stream can move to another owner thread without making its methods concurrent.
pub trait CaptureStream: Send {
    /// Reads the stable stream identifier on the owning thread. Infallible.
    fn id(&self) -> StreamId;

    /// Sets the refresh rate on the owning thread. Zero selects manual refresh.
    /// The backend may cap the rate and reports capture failures through stream events.
    fn set_max_fps(&mut self, fps: u8);

    /// Pauses or resumes on the owning thread. Backend failures are reported through stream events.
    fn set_paused(&mut self, paused: bool);

    /// Requests one fresh frame on the owning thread, even while paused or in manual mode.
    /// Capture failures are reported through stream events.
    fn request_refresh(&mut self);

    /// Changes the source on the owning thread. Returns an error if the new region or source cannot be captured.
    fn update_source(&mut self, source: CaptureSource) -> Result<(), CaptureError>;

    /// Stops and releases the stream on the owning thread. An already stopped stream is harmless.
    /// Cleanup failures are handled by the backend.
    fn stop(self: Box<Self>);
}

pub trait ScreenCapturer {
    /// Returns the discovered capture capabilities on the UI thread. Unsupported features are reported as capabilities.
    fn capabilities(&self) -> PlatformCapabilities;

    /// Enumerates the monitors on the UI thread. Returns a platform error if enumeration fails.
    fn enumerate_monitors(&self) -> Result<VirtualDesktop, CaptureError>;

    /// Takes one closely timed freeze-frame per monitor on the UI thread.
    /// Returns an error if the backend cannot obtain the requested freeze-frames.
    fn capture_all_monitors_once(&self) -> Result<Vec<(MonitorId, CpuImage)>, CaptureError>;

    /// Captures a physical-pixel region on the UI thread for one-shot export.
    /// Returns an error for a missing monitor, invalid region or failed capture.
    fn capture_region_once(
        &self,
        monitor: MonitorId,
        rect: ScreenRect,
    ) -> Result<CpuImage, CaptureError>;

    /// Starts a live stream on the UI thread. Returns an error if the source cannot be opened.
    /// Later failures are delivered through the supplied event sink.
    fn start_stream(
        &self,
        req: StreamRequest,
        sink: Arc<dyn EventSink>,
    ) -> Result<Box<dyn CaptureStream>, CaptureError>;
}
