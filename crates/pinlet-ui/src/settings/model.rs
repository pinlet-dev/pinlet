use pinlet_core::{
    config::AppConfig,
    controller::{TrayCommand, WidgetAction},
    geometry::PhysSize,
    hotkey::HotkeySpec,
    i18n::AppLanguage,
    widget::{Interaction, WidgetId, WidgetState},
};

#[derive(Clone, Debug, PartialEq)]
pub enum SettingsChange {
    Config(Box<AppConfig>),
    SetLanguage(AppLanguage),
    SetExcludeFromCapture(bool),
    WidgetAction(WidgetId, WidgetAction),
    CloseAllWidgets,
    ProbeHotkey(HotkeySpec),
    PickSaveDir,
    OpenSaveDir,
    PickRecordingDir,
    OpenRecordingDir,
    ProbeWebRuntime,
    ClearWebData,
    OpenWebRuntimePage,
    OpenExtensionFolder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebRuntimeStatus {
    Unchecked,
    Available(String),
    Missing,
    Disabled,
}

/// Presentation data from the controller's widget snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WidgetRow {
    pub id: WidgetId,
    pub title: String,
    pub live: bool,
    pub size: PhysSize,
    pub opacity_percent: u8,
    pub visible: bool,
    pub interaction: Interaction,
}

impl From<WidgetState> for WidgetRow {
    fn from(widget: WidgetState) -> Self {
        Self {
            id: widget.id,
            live: widget.is_live(),
            size: widget.frame.size(),
            opacity_percent: (widget.opacity.get() * 100.0).round() as u8,
            visible: widget.visible,
            interaction: widget.interaction,
            title: widget.title,
        }
    }
}

#[derive(Default)]
pub(super) struct Changes {
    pub settings: Vec<SettingsChange>,
    pub visibility: Vec<TrayCommand>,
    pub repository: Option<&'static str>,
}
