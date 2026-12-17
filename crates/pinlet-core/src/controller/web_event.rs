use crate::{
    controller::ToastKind,
    geometry::{MonitorId, ScreenRect},
    image::CpuImage,
    web::{
        input_mode::ModeRequest,
        picker::PickerOutcome,
        protocol::{ClipCreateRequest, RefreshCookiesRequest},
        CssRect, WebUrl,
    },
    widget::{WidgetId, WindowToken},
};

#[derive(Clone, Debug, PartialEq)]
pub enum WebEvent {
    /// Wakes the UI thread for a completion whose platform payload remains on the STA.
    PlatformWork,
    ProbeRuntime,
    ClearProfile,
    OpenRuntimePage,
    OpenExtensionFolder,
    Notice {
        kind: ToastKind,
        message: &'static str,
    },
    LocalizedNotice {
        kind: ToastKind,
        message: crate::i18n::NoticeText,
    },
    RegionResized {
        id: WidgetId,
        frame: ScreenRect,
        region: CssRect,
    },
    Engine(EngineEvent),
    Created {
        id: WidgetId,
    },
    CreateFailed {
        id: WidgetId,
        error: WebErrorInfo,
    },
    Page {
        id: WidgetId,
        event: PageEvent,
    },
    Mode {
        id: WidgetId,
        req: ModeRequest,
    },
    ClipRequested {
        conn: IngressConnId,
        req: Box<ClipCreateRequest>,
    },
    PickerOutcome(PickerOutcome),
    Preview {
        request_id: u64,
        result: Result<Box<CpuImage>, String>,
    },
    CookiesApplied {
        id: WidgetId,
        applied: u32,
        rejected: u32,
    },
    CompanionState(CompanionState),
    ClipboardText(Option<String>),
    CookieRefreshRequested {
        conn: IngressConnId,
        req: Box<RefreshCookiesRequest>,
    },
    BrowserProbed(Option<ActiveBrowserTarget>),
    ForegroundProbed(ForegroundTarget),
    UrlPromptSubmitted(WebUrl),
    UrlPromptCancelled,
}

/// Target local desktop application window locked for read-only WGC monitoring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowMonitorTarget {
    pub window: WindowToken,
    pub frame: ScreenRect,
    pub monitor: MonitorId,
    pub title: String,
}

/// Three-way mutually exclusive foreground target classification on `Ctrl+Alt+W`.
#[derive(Clone, Debug, PartialEq)]
pub enum ForegroundTarget {
    /// Path A: Mainstream browser displaying a valid external http(s) URL.
    BrowserWeb(ActiveBrowserTarget),
    /// Path B: Desktop blank area, Pinlet itself, or browser internal page without external URL.
    BuiltInBrowser { initial_url: Option<WebUrl> },
    /// Path C: Non-browser local desktop application window for read-only WGC monitoring.
    LocalWindow(WindowMonitorTarget),
}

/// Foreground browser metadata probed without any browser extension.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveBrowserTarget {
    pub url: WebUrl,
    pub viewport: ScreenRect,
    pub monitor: MonitorId,
    pub dpr: f32,
    pub title: String,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct IngressConnId(pub u64);

pub type EngineEvent = EngineView;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum EngineView {
    #[default]
    Cold,
    Warming,
    Warm,
    Draining,
    Failed {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebErrorInfo {
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageEvent {
    Title(String),
    NavStarted,
    NavDone,
    NavFailed { code: i32 },
    ProcessFailed { kind: String },
    Crashed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CompanionState {
    #[default]
    Off,
    Listening,
    Error(String),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WebWidgetAction {
    ToggleInteractive,
    Reload,
    Back,
    Forward,
    ToggleMute,
    OpenInBrowser,
    CopyUrl,
    ResyncLogin,
    ResetViewport,
    ClearSiteData,
}
