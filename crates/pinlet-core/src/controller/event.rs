use std::path::PathBuf;

use thiserror::Error;

use super::web_event::{WebEvent, WebWidgetAction};

use crate::{
    config::AppConfig,
    geometry::{MonitorId, ScreenRect, VirtualDesktop},
    hotkey::{HotkeyAction, HotkeySpec, Modifiers},
    image::CpuImage,
    recording::RecordingControlAction,
    widget::{Interaction, WidgetId, WindowToken},
};

#[derive(Clone, Debug, PartialEq)]
pub enum AppEvent {
    Boot {
        autostart_launch: bool,
    },
    Hotkey(HotkeyAction),
    HotkeyRegistrationFailed {
        action: HotkeyAction,
        spec: HotkeySpec,
        reason: HotkeyError,
    },
    Tray(TrayCommand),
    Selection(SelectionOutcome),
    ScreenAnnotate(ScreenAnnotateOutcome),
    ScrollCapture(ScrollCaptureOutcome),
    Widget {
        id: WidgetId,
        event: WidgetEvent,
    },
    Stream {
        id: WidgetId,
        status: StreamStatus,
    },
    DisplaysChanged(VirtualDesktop),
    SettingsChanged(Box<AppConfig>),
    SetLanguage(crate::i18n::AppLanguage),
    SetExcludeFromCapture(bool),
    SettingsClosed,
    ExportFinished {
        request_id: u64,
        result: Result<ExportOutcome, String>,
    },
    SecondInstanceLaunched,
    QuitRequested,
    Web(WebEvent),
    RecordingControl(RecordingControlAction),
    RecordingFinished(Result<PathBuf, String>),
    RecordingCancelled,
    /// Emitted when the OS active foreground window changes (`EVENT_SYSTEM_FOREGROUND`).
    ForegroundWindowChanged(WindowToken),
    /// Emitted when a window starts minimizing (`EVENT_SYSTEM_MINIMIZESTART`).
    WindowMinimizeStarted(WindowToken),
    /// Emitted by the monitor fallback timer when `IsIconic(hwnd)` is observed true.
    WindowMinimizePolled(WindowToken),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectionOutcome {
    Completed {
        monitor: MonitorId,
        rect: ScreenRect,
        modifiers: Modifiers,
        window_hint: Option<WindowHint>,
    },
    StaticPin {
        monitor: MonitorId,
        rect: ScreenRect,
        modifiers: Modifiers,
    },
    RealtimeRegion {
        monitor: MonitorId,
        rect: ScreenRect,
        window_hint: Option<WindowHint>,
    },
    RecordRegion {
        monitor: MonitorId,
        rect: ScreenRect,
    },
    RecordFullScreen {
        monitor: MonitorId,
    },
    ScrollCapture {
        monitor: MonitorId,
        rect: ScreenRect,
    },
    Cancelled,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenAnnotateOutcome {
    Copy(Box<CpuImage>),
    Save(Box<CpuImage>),
    Pin {
        monitor: MonitorId,
        image: Box<CpuImage>,
    },
    Cancelled,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScrollCaptureOutcome {
    Copy(Box<CpuImage>),
    Save(Box<CpuImage>),
    Pin {
        monitor: MonitorId,
        image: Box<CpuImage>,
    },
    Cancelled,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowHint {
    pub window: WindowToken,
    pub frame: ScreenRect,
    pub title: String,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WidgetEvent {
    Moved(ScreenRect),
    Resized(ScreenRect),
    OpacityWheel { notches: i32 },
    ScaleWheel { notches: i32 },
    ContextAction(WidgetAction),
    CloseRequested,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WidgetAction {
    TogglePause,
    RefreshNow,
    ToggleMode,
    ToggleAlwaysOnTop,
    SetInteraction(Interaction),
    ResetScale,
    CopyToClipboard,
    SaveToFile,
    Close,
    SetOpacityPercent(u8),
    ToggleSourceCloak,
    Web(WebWidgetAction),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    PinRegion,
    OpenSettings,
    ToggleAllVisible,
    ToggleAllClickThrough,
    CloseAllWidgets,
    ToggleAutostart,
    ShowWidget(WidgetId),
    CloseWidget(WidgetId),
    About,
    Quit,
    PinWebRegion,
    ToggleWebInteractive(WidgetId),
    RecordRegion,
    RecordFullScreen,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamStatus {
    Started,
    Frame,
    Stalled,
    Recovering { reason: String },
    Recovered,
    SourceMinimized,
    SourceRestored,
    SourceClosed,
    Fatal { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportOutcome {
    Clipboard,
    File(PathBuf),
}

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum HotkeyError {
    #[error("hotkey is already in use by another application")]
    Conflict,
    #[error("invalid hotkey: {0}")]
    Invalid(String),
    #[error("platform error: {0}")]
    Platform(String),
}
