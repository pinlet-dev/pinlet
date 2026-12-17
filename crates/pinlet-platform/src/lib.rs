//! Platform-neutral interface for Pinlet backends.

#![forbid(unsafe_code)]

pub mod autostart;
pub mod capabilities;
pub mod capture;
pub mod clipboard;
pub mod events;
pub mod hotkey;
pub mod overlay;
pub mod paths;
pub mod tray;
pub mod ui_host;
pub mod web;
pub mod web_ingress;

use pinlet_core::geometry::VirtualDesktop;

pub use autostart::AutostartService;
pub use capabilities::PlatformCapabilities;
pub use capture::{
    CaptureError, CaptureSource, CaptureStream, ScreenCapturer, StreamId, StreamRequest,
};
pub use clipboard::ClipboardService;
pub use events::{AppEvent, EventSink, UiWaker};
pub use hotkey::{GlobalHotkeyManager, HotkeyError};
pub use overlay::{
    OverlayError, SelectionRequest, WidgetPatch, WidgetWindowSpec, WindowOverlayEngine,
};
pub use paths::PlatformPaths;
pub use tray::{ToastKind, TrayMenuModel, TrayService};
pub use ui_host::UiHost;
pub use web::{NullPicker, NullWebEngine, WebPicker, WebWidgetEngine};
pub use web_ingress::{ClipIngress, NullIngress};

/// The services and monitor snapshot owned by the native UI thread.
pub struct Platform {
    pub capabilities: PlatformCapabilities,
    pub capturer: Box<dyn ScreenCapturer>,
    pub hotkeys: Box<dyn GlobalHotkeyManager>,
    pub overlay: Box<dyn WindowOverlayEngine>,
    pub tray: Box<dyn TrayService>,
    pub clipboard: Box<dyn ClipboardService>,
    pub autostart: Box<dyn AutostartService>,
    pub ui: Box<dyn UiHost>,
    pub paths: PlatformPaths,
    pub desktop: VirtualDesktop,
    pub web: Box<dyn WebWidgetEngine>,
    pub web_picker: Box<dyn WebPicker>,
    pub ingress: Box<dyn ClipIngress>,
}

/// The event callback invoked by the native runtime on the UI thread.
pub type EventHandler = dyn FnMut(AppEvent, &mut Platform);

pub trait PlatformRuntime {
    /// Runs and dispatches events on the calling main UI thread until quit.
    /// Returns the process exit code, with a nonzero code for an unrecoverable runtime failure.
    fn run(self: Box<Self>, handler: Box<EventHandler>) -> i32;
}
