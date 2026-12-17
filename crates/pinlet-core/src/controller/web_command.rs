use crate::{
    config::WebConfig,
    geometry::ScreenRect,
    web::{
        cookie::CookieRecord,
        input_mode::{InputEffect, WebInputMode},
        picker::HandoffToken,
        protocol::ClipReply,
        WebUrl,
    },
    widget::{WidgetId, WidgetState},
};

use super::web_event::IngressConnId;

#[derive(Clone, Debug)]
pub enum WebCommand {
    Create(Box<WebCreate>),
    ApplyGeometry {
        id: WidgetId,
        k: f32,
        frame: ScreenRect,
        commit: GeometryCommit,
    },
    SetInputMode {
        id: WidgetId,
        mode: WebInputMode,
        effects: Vec<InputEffect>,
    },
    Nav {
        id: WidgetId,
        action: NavAction,
    },
    SetMuted {
        id: WidgetId,
        muted: bool,
    },
    SyncCookies {
        id: WidgetId,
        cookies: Vec<CookieRecord>,
    },
    ToggleInteractiveAtCursor,
    ProbeActiveBrowser,
    ReadClipboardForPicker,
    PromptWebUrl,
    BeginPicker {
        url: WebUrl,
    },
    BeginBuiltInPicker {
        initial_url: Option<WebUrl>,
    },
    CancelPicker,
    CapturePreview {
        id: WidgetId,
        request_id: u64,
    },
    ReplyIngress {
        conn: IngressConnId,
        reply: ClipReply,
    },
    SetCompanion {
        enabled: bool,
    },
    ClearWebData {
        scope: ClearScope,
    },
    OpenExternal {
        url: WebUrl,
    },
    CopyUrl {
        url: WebUrl,
    },
    Shutdown,
}

#[derive(Clone, Debug)]
pub struct WebCreate {
    pub state: WidgetState,
    pub cookies: Vec<CookieRecord>,
    pub handoff: Option<HandoffToken>,
    pub wheel_opacity_step: f32,
    pub web: WebConfig,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GeometryCommit {
    Live,
    Final,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavAction {
    Reload,
    Back,
    Forward,
    Go(WebUrl),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClearScope {
    AllSites,
    Site(String),
}
