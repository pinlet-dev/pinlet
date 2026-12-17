use std::collections::{HashMap, HashSet};

use crate::{
    geometry::ScreenRect,
    web::{input_mode::WebInputMode, placement::ProbeResult},
    widget::WidgetId,
};

use super::web_event::{CompanionState, EngineView, IngressConnId};

#[derive(Default, Debug)]
pub struct WebState {
    pub engine: EngineView,
    pub modes: HashMap<WidgetId, WebInputMode>,
    pub interactive: Option<WidgetId>,
    pub ime_composing: HashSet<WidgetId>,
    pub picker: PickerView,
    pub picker_is_muted: bool,
    pub picker_always_on_top: bool,
    pub companion: CompanionState,
    pub pending_clips: HashMap<IngressConnId, PendingClip>,
    pub next_preview_id: u64,
    pub(super) clipboard_pending: bool,
    pub(super) browser_probe_pending: bool,
    pub(super) url_prompt_pending: bool,
    pub(super) last_ingress_ms: Option<u64>,
    pub(super) ingress_viewport: Option<ProbeResult>,
    pub(super) awaiting_creation: HashSet<WidgetId>,
    pub(super) restoring: HashSet<WidgetId>,
    pub(super) enter_after_create: HashSet<WidgetId>,
    pub(super) previews: HashMap<u64, PendingPreview>,
    pub(super) notices: HashSet<(WebNotice, String)>,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum PickerView {
    #[default]
    Idle,
    Active,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingClip {
    pub id: WidgetId,
    pub req_id: String,
}

#[derive(Copy, Clone, Debug)]
pub(super) struct PendingPreview {
    pub id: WidgetId,
    pub crop: ScreenRect,
    pub save: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum WebNotice {
    Runtime,
    Engine,
    Companion,
    Focus,
}
