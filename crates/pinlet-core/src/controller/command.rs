use std::path::PathBuf;

use crate::{
    config::{AppConfig, HotkeyConfig, ImageFormat},
    geometry::{MonitorId, ScreenRect, VirtualDesktop},
    image::CpuImage,
    recording::{RecordingControlAction, RecordingFps},
    widget::{Interaction, Opacity, SourceHealth, WidgetId, WidgetState, WindowToken},
};

use super::{
    event::WindowHint,
    web_command::WebCommand,
    web_event::{ActiveBrowserTarget, WindowMonitorTarget},
};

#[derive(Clone, Debug)]
pub enum AppCommand {
    RegisterHotkeys(HotkeyConfig),
    PlayTrayReady,
    BeginSelection(SelectionRequest),
    CancelSelection,
    BeginScreenAnnotate {
        desktop: VirtualDesktop,
    },
    CancelScreenAnnotate,
    BeginScrollCapture {
        monitor: MonitorId,
        rect: ScreenRect,
        accent: [u8; 3],
    },
    CancelScrollCapture,
    CreateWidget {
        state: WidgetState,
        initial_frame_from_selection: bool,
    },
    CreateSnapshotWidget {
        state: Box<WidgetState>,
        image: Box<CpuImage>,
    },
    ApplyWidgetPatch {
        id: WidgetId,
        patch: WidgetPatch,
    },
    DestroyWidget(WidgetId),
    StartStream {
        id: WidgetId,
        request: StreamRequest,
    },
    UpdateStream {
        id: WidgetId,
        max_fps: Option<u8>,
        paused: Option<bool>,
    },
    StopStream(WidgetId),
    RefreshWidgetNow(WidgetId),
    Export(ExportRequest),
    OpenSettings {
        config: Box<AppConfig>,
        widgets: Vec<WidgetState>,
    },
    UpdateSettingsWidgets(Vec<WidgetState>),
    UpdateCaptureAffinity {
        exclude_from_capture: bool,
    },
    CloseSettings,
    SetAutostart(bool),
    PersistConfig(Box<AppConfig>),
    PersistConfigNow(Box<AppConfig>),
    PersistWidgets(Vec<WidgetState>),
    UpdateTray(TrayMenuModel),
    Toast(ToastKind, String),
    ShowNotificationCard(NotificationCard),
    Quit,
    Web(WebCommand),
    StartRecording {
        target: RecordingTarget,
        fps: RecordingFps,
        dir: Option<PathBuf>,
    },
    ControlRecording(RecordingControlAction),
    StopRecording,
    /// Applies or removes Windows `DWMWA_CLOAK` on a monitored local application window.
    SetWindowCloak {
        window: WindowToken,
        cloaked: bool,
    },
    /// Intercepts minimization on a monitored window: restores without activation
    /// (`SW_SHOWNOACTIVATE`), applies `DWMWA_CLOAK`, and lowers foreground focus so
    /// clicking its taskbar button re-activates it.
    InterceptMinimizeToCloak {
        window: WindowToken,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordingTarget {
    Region {
        monitor: MonitorId,
        rect: ScreenRect,
    },
    FullScreenMonitor(MonitorId),
    FullScreenAtCursor,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum SelectionPurpose {
    #[default]
    Capture,
    RealtimeWeb(Box<ActiveBrowserTarget>),
    WindowMonitor(Box<WindowMonitorTarget>),
    RealtimeScreen,
    RecordRegion,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRequest {
    pub request_id: u64,
    pub source: ExportSource,
    pub target: ExportTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportSource {
    Selection(ScreenRect, MonitorId),
    Widget(WidgetId),
    Image(Box<CpuImage>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportTarget {
    Clipboard,
    File {
        /// Omission selects the platform's default save directory.
        dir: Option<PathBuf>,
        format: ImageFormat,
        jpeg_quality: u8,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationCard {
    ScreenshotSaved { path: PathBuf },
    RecordingSaved { path: PathBuf },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug)]
pub struct SelectionRequest {
    pub desktop: VirtualDesktop,
    /// The executor fills this with one freeze-frame per monitor before opening the overlay.
    pub frozen: Vec<(MonitorId, CpuImage)>,
    /// Topmost candidate first. Supplied by the executor before opening the overlay.
    pub windows: Vec<WindowHint>,
    pub accent: [u8; 3],
    pub min_selection_px: u32,
    pub purpose: SelectionPurpose,
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct WidgetPatch {
    pub frame: Option<ScreenRect>,
    pub opacity: Option<Opacity>,
    pub always_on_top: Option<bool>,
    pub interaction: Option<Interaction>,
    pub visible: Option<bool>,
    pub health: Option<SourceHealth>,
    pub title: Option<String>,
    pub lock_aspect: Option<bool>,
    pub mode_snapshot_freeze: bool,
    pub source_cloaked: Option<bool>,
    pub monitor_frozen: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayMenuModel {
    pub begin_selection_hotkey_label: String,
    pub widgets: Vec<(WidgetId, String, bool)>,
    pub autostart: bool,
    pub all_visible: bool,
    pub pin_web_region_hotkey_label: Option<String>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct StreamId(pub u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureSource {
    ScreenRegion {
        monitor: MonitorId,
        rect: ScreenRect,
    },
    Window {
        window: WindowToken,
        crop: ScreenRect,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamRequest {
    pub id: StreamId,
    pub source: CaptureSource,
    /// Zero selects manual refresh.
    pub max_fps: u8,
    pub include_cursor: bool,
}
