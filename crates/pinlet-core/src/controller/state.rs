use std::collections::{HashMap, HashSet};

use super::{command::SelectionPurpose, web_state::WebState, window_monitor::WindowMonitorState};

use crate::{
    config::AppConfig,
    geometry::VirtualDesktop,
    i18n::{I18nStrings, ResolvedLanguage},
    widget::{
        DesktopWidgetKind, IdAllocator, LiveSource, WidgetId, WidgetRegistry, WidgetState,
        WindowToken,
    },
};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Booting,
    Running,
    ShuttingDown,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Interactive {
    Idle,
    Selecting,
    ScreenAnnotating,
    ScrollCapturing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlatformCapabilities {
    pub os_name: String,
    pub os_build: u32,
    pub window_bound_capture: bool,
    pub exclude_self_from_capture: bool,
    pub system_backdrop_blur: bool,
    pub rounded_window_corners: bool,
    pub max_capture_fps: u8,
    pub web_widgets: bool,
    pub web_runtime_version: Option<String>,
    pub companion_ingress: bool,
}

#[derive(Debug)]
pub struct AppState {
    pub(super) lifecycle: Lifecycle,
    pub(super) interactive: Interactive,
    pub(super) settings_open: bool,
    pub(super) config: AppConfig,
    pub(super) widgets: WidgetRegistry,
    pub(super) desktop: VirtualDesktop,
    pub(super) next_export_id: u64,
    pub web: WebState,
    pub monitors: HashMap<WidgetId, WindowMonitorState>,
}

impl AppState {
    pub fn lifecycle(&self) -> Lifecycle {
        self.lifecycle
    }

    pub fn interactive(&self) -> Interactive {
        self.interactive
    }

    pub fn settings_open(&self) -> bool {
        self.settings_open
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    pub fn widgets(&self) -> &WidgetRegistry {
        &self.widgets
    }

    pub fn desktop(&self) -> &VirtualDesktop {
        &self.desktop
    }

    pub fn monitors(&self) -> &HashMap<WidgetId, WindowMonitorState> {
        &self.monitors
    }

    /// Returns the deduplicated list of live (non-frozen) monitored source window handles.
    pub fn active_monitor_windows(&self) -> Vec<WindowToken> {
        let mut windows: Vec<WindowToken> = self
            .monitors
            .values()
            .filter(|entry| !entry.frozen_on_close)
            .map(|entry| entry.source_window)
            .collect();
        windows.sort_by_key(|token| token.0);
        windows.dedup();
        windows
    }

    /// Returns the mutually exclusive v2.5 desktop widget classification for `id`.
    pub fn desktop_widget_kind(&self, id: WidgetId) -> Option<DesktopWidgetKind> {
        if self.monitors.contains_key(&id) {
            return Some(DesktopWidgetKind::WindowMonitor);
        }
        self.widgets.get(id).and_then(WidgetState::desktop_kind)
    }
}

/// Pure reducer state owned by the app's UI thread.
#[derive(Debug)]
pub struct AppController {
    system_language: ResolvedLanguage,
    pub(super) state: AppState,
    pub(super) widget_ids: IdAllocator,
    pub(super) remembered_sources: HashMap<WidgetId, LiveSource>,
    pub(super) restored_widgets: Vec<WidgetState>,
    pub(super) capabilities: PlatformCapabilities,
    pub(super) window_capture_pending: bool,
    pub(super) config_needs_persist: bool,
    pub(super) begin_hotkey_available: bool,
    pub(super) pinning_enabled: bool,
    pub(super) now_unix_ms: u64,
    pub(super) now_monotonic_ms: u64,
    pub(super) selection_purpose: SelectionPurpose,
    pub(super) recording_active: bool,
    pub(super) screenshot_export_ids: HashSet<u64>,
    pub(super) clipboard_toast_export_ids: HashSet<u64>,
}

impl AppController {
    pub fn new(config: AppConfig, desktop: VirtualDesktop) -> Self {
        let validated = config.clone().validated();
        let config_needs_persist = config != validated;
        Self {
            system_language: ResolvedLanguage::default(),
            state: AppState {
                lifecycle: Lifecycle::Booting,
                interactive: Interactive::Idle,
                settings_open: false,
                config: validated,
                widgets: WidgetRegistry::default(),
                desktop,
                next_export_id: 1,
                web: WebState::default(),
                monitors: HashMap::new(),
            },
            widget_ids: IdAllocator::default(),
            remembered_sources: HashMap::new(),
            restored_widgets: Vec::new(),
            capabilities: PlatformCapabilities::default(),
            window_capture_pending: false,
            config_needs_persist,
            begin_hotkey_available: true,
            pinning_enabled: true,
            now_unix_ms: 0,
            now_monotonic_ms: 0,
            selection_purpose: SelectionPurpose::Capture,
            recording_active: false,
            screenshot_export_ids: HashSet::new(),
            clipboard_toast_export_ids: HashSet::new(),
        }
    }

    pub fn state(&self) -> &AppState {
        &self.state
    }

    pub fn set_capabilities(&mut self, capabilities: PlatformCapabilities) {
        self.capabilities = capabilities;
    }

    pub fn set_system_language(&mut self, language: ResolvedLanguage) {
        self.system_language = language;
    }

    pub(super) fn strings(&self) -> &'static I18nStrings {
        self.state
            .config
            .general
            .language
            .explicit()
            .unwrap_or(self.system_language)
            .strings()
    }

    /// Keeps restored window sources intact until the startup access probe resolves.
    pub fn set_window_capture_pending(&mut self, pending: bool) {
        self.window_capture_pending = pending;
    }

    /// Controls whether an unmodified selection may create a widget.
    pub fn set_pinning_enabled(&mut self, enabled: bool) {
        self.pinning_enabled = enabled;
    }

    /// Avoids reusing IDs already present in the on-disk snapshot cache.
    pub fn seed_widget_ids_after(&mut self, id: WidgetId) {
        self.widget_ids.seed_after(id);
    }

    /// Supplies a timestamp from the executor for subsequently pinned widgets.
    pub fn set_now_unix_ms(&mut self, now_unix_ms: u64) {
        self.now_unix_ms = now_unix_ms;
    }

    /// Supplies a monotonic millisecond clock from the executor for debounce guards.
    pub fn set_now_monotonic_ms(&mut self, now_monotonic_ms: u64) {
        self.now_monotonic_ms = now_monotonic_ms;
    }

    /// Tells the controller to write back a configuration repaired by the store.
    pub fn mark_config_repaired(&mut self) {
        self.config_needs_persist = true;
    }

    /// Supplies saved widgets in back-to-front order before Boot.
    /// Any live handles have already been resolved by the caller.
    pub fn set_restored_widgets(&mut self, widgets: Vec<WidgetState>) {
        if self.state.lifecycle == Lifecycle::Booting {
            self.restored_widgets = widgets;
        }
    }
}
