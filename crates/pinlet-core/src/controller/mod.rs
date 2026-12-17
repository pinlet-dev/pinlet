//! Pure Pinlet state transitions and the data exchanged with the platform.

pub mod command;
pub mod event;
mod realtime;
pub mod reducer;
mod screen_annotate;
mod scroll_capture;
pub mod state;
mod streams;
pub mod web_command;
pub mod web_event;
mod web_reducer;
mod web_reducer_ingress;
mod web_reducer_mode;
mod web_reducer_ui;
pub mod web_state;
mod widgets;
pub mod window_monitor;

pub use command::{
    AppCommand, CaptureSource, ExportRequest, ExportSource, ExportTarget, NotificationCard,
    RecordingTarget, SelectionPurpose, SelectionRequest, StreamId, StreamRequest, ToastKind,
    TrayMenuModel, WidgetPatch,
};
pub use event::{
    AppEvent, ExportOutcome, HotkeyError, ScreenAnnotateOutcome, ScrollCaptureOutcome,
    SelectionOutcome, StreamStatus, TrayCommand, WidgetAction, WidgetEvent, WindowHint,
};
pub use state::{AppController, AppState, Interactive, Lifecycle, PlatformCapabilities};
pub use web_command::{ClearScope, GeometryCommit, NavAction, WebCommand, WebCreate};
pub use web_event::{
    ActiveBrowserTarget, CompanionState, EngineEvent, EngineView, ForegroundTarget, IngressConnId,
    PageEvent, WebErrorInfo, WebEvent, WebWidgetAction, WindowMonitorTarget,
};
pub use window_monitor::{WindowMonitorState, MINIMIZE_INTERCEPT_DEBOUNCE_MS};

#[cfg(test)]
mod tests;
