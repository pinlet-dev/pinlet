//! UI-thread Web engine and picker contracts.

use std::{collections::HashSet, time::Instant};

use pinlet_core::{
    config::{WebConfig, WidgetLauncherStyle},
    geometry::{MonitorInfo, ScreenRect},
    hotkey::HotkeySpec,
    web::{
        cookie::CookieRecord,
        input_mode::{InputEffect, WebInputMode},
        WebUrl,
    },
    widget::WidgetId,
};
use thiserror::Error;

pub use pinlet_core::controller::{ClearScope, GeometryCommit, NavAction, WebCreate};

use crate::WidgetPatch;

#[derive(Clone, Debug, PartialEq)]
pub enum WebRuntimeInfo {
    Available { version: String },
    Missing,
    Disabled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebEngineState {
    Cold,
    Warming,
    Warm,
    Draining,
    Failed,
}

#[derive(Error, Debug, Clone)]
pub enum WebError {
    #[error("WebView2 runtime missing")]
    RuntimeMissing,
    #[error("profile is locked by another process")]
    ProfileLocked,
    #[error("engine creation failed: {0}")]
    Engine(String),
    #[error("controller creation failed: {0}")]
    Controller(String),
    #[error("navigation blocked: {0}")]
    Blocked(String),
    #[error("too many web widgets (max {0})")]
    LimitReached(u32),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("platform error: {0}")]
    Platform(String),
}

/// UI-thread only. Asynchronous completions are published through the event sink.
pub trait WebWidgetEngine {
    fn runtime_info(&self) -> WebRuntimeInfo;
    fn engine_state(&self) -> WebEngineState;
    fn live_count(&self) -> usize;
    fn create(&mut self, spec: WebCreate) -> Result<(), WebError>;
    fn apply_patch(&mut self, id: WidgetId, patch: WidgetPatch);
    fn apply_geometry(&mut self, id: WidgetId, k: f32, frame: ScreenRect, commit: GeometryCommit);
    fn set_input_mode(&mut self, id: WidgetId, mode: WebInputMode, effects: &[InputEffect]);
    fn navigate(&mut self, id: WidgetId, action: NavAction);
    fn set_muted(&mut self, id: WidgetId, muted: bool);
    fn sync_cookies(&mut self, id: WidgetId, cookies: Vec<CookieRecord>);
    fn toggle_interactive_at_cursor(&mut self);
    fn capture_preview(&mut self, id: WidgetId, request_id: u64);
    fn clear_data(&mut self, scope: ClearScope);
    fn destroy(&mut self, id: WidgetId);
    fn shutdown(&mut self);
    fn next_deadline(&self) -> Option<Instant>;
    fn on_timer(&mut self, now: Instant);
    /// Hosts currently represented in the saved clip list, without URL paths or queries.
    fn set_saved_hosts(&mut self, _: HashSet<String>) {}
    fn set_click_through_shortcut(&mut self, _: Option<HotkeySpec>) {}
    /// Applies Web settings to the current engine and its live widgets.
    fn configure(&mut self, _config: &pinlet_core::config::WebConfig) {}
    fn refresh_language(&mut self) {}
}

pub struct WebPickRequest {
    pub url: Option<WebUrl>,
    pub monitor: MonitorInfo,
    pub accent: [u8; 3],
    pub web: WebConfig,
    pub launcher_style: WidgetLauncherStyle,
    pub dark_mode: bool,
    pub is_muted: bool,
    pub always_on_top: bool,
}

/// Asynchronous picker outcomes are published through the event sink.
pub trait WebPicker {
    fn begin(&mut self, req: WebPickRequest) -> Result<(), WebError>;
    fn cancel(&mut self);
    fn is_active(&self) -> bool;
    fn refresh_language(&mut self) {}
}

#[derive(Default)]
pub struct NullWebEngine;

impl WebWidgetEngine for NullWebEngine {
    fn runtime_info(&self) -> WebRuntimeInfo {
        WebRuntimeInfo::Disabled
    }
    fn engine_state(&self) -> WebEngineState {
        WebEngineState::Cold
    }
    fn live_count(&self) -> usize {
        0
    }
    fn create(&mut self, _: WebCreate) -> Result<(), WebError> {
        Err(WebError::Unsupported("web widgets".into()))
    }
    fn apply_patch(&mut self, _: WidgetId, _: WidgetPatch) {}
    fn apply_geometry(&mut self, _: WidgetId, _: f32, _: ScreenRect, _: GeometryCommit) {}
    fn set_input_mode(&mut self, _: WidgetId, _: WebInputMode, _: &[InputEffect]) {}
    fn navigate(&mut self, _: WidgetId, _: NavAction) {}
    fn set_muted(&mut self, _: WidgetId, _: bool) {}
    fn sync_cookies(&mut self, _: WidgetId, _: Vec<CookieRecord>) {}
    fn toggle_interactive_at_cursor(&mut self) {}
    fn capture_preview(&mut self, _: WidgetId, _: u64) {}
    fn clear_data(&mut self, _: ClearScope) {}
    fn destroy(&mut self, _: WidgetId) {}
    fn shutdown(&mut self) {}
    fn next_deadline(&self) -> Option<Instant> {
        None
    }
    fn on_timer(&mut self, _: Instant) {}
}

#[derive(Default)]
pub struct NullPicker;

impl WebPicker for NullPicker {
    fn begin(&mut self, _: WebPickRequest) -> Result<(), WebError> {
        Err(WebError::Unsupported("web picker".into()))
    }
    fn cancel(&mut self) {}
    fn is_active(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use pinlet_core::{
        geometry::{MonitorId, ScreenRect},
        widget::{WidgetMode, WidgetState},
    };

    use super::*;

    #[test]
    fn null_engine_is_disabled_and_never_schedules_work() {
        let mut engine: Box<dyn WebWidgetEngine> = Box::new(NullWebEngine);
        let id = WidgetId(1);
        let result = engine.create(WebCreate {
            state: WidgetState::from_selection(
                id,
                ScreenRect::new(0, 0, 10, 10),
                WidgetMode::Snapshot,
                &Default::default(),
                0,
            ),
            cookies: Vec::new(),
            handoff: None,
            wheel_opacity_step: 0.05,
            web: WebConfig::default(),
        });
        assert!(matches!(result, Err(WebError::Unsupported(_))));
        engine.on_timer(Instant::now());
        engine.destroy(id);
        engine.shutdown();
        assert_eq!(engine.runtime_info(), WebRuntimeInfo::Disabled);
        assert_eq!(engine.engine_state(), WebEngineState::Cold);
        assert_eq!(engine.live_count(), 0);
        assert_eq!(engine.next_deadline(), None);
    }

    #[test]
    fn null_picker_reports_unsupported_and_stays_inactive() {
        let mut picker: Box<dyn WebPicker> = Box::new(NullPicker);
        let rect = ScreenRect::new(0, 0, 1920, 1080);
        assert!(matches!(
            picker.begin(WebPickRequest {
                url: Some(WebUrl::parse("https://example.test").unwrap()),
                monitor: MonitorInfo {
                    id: MonitorId(1),
                    name: "Display".into(),
                    bounds: rect,
                    work_area: rect,
                    dpi: 96,
                    scale: 1.0,
                    is_primary: true,
                    refresh_hz: 60.0,
                },
                accent: [0, 229, 255],
                web: WebConfig::default(),
                launcher_style: WidgetLauncherStyle::default(),
                dark_mode: true,
                is_muted: false,
                always_on_top: true,
            }),
            Err(WebError::Unsupported(_))
        ));
        picker.cancel();
        assert!(!picker.is_active());
    }
}
