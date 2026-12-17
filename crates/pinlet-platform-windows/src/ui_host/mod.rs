pub(crate) mod folder;
mod quick_toast;
mod settings_window;
mod toast_card;
mod url_prompt;
pub(crate) mod window;

#[cfg(test)]
mod backdrop_probe;
#[cfg(test)]
mod native_tests;

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Instant};

use pinlet_core::{
    config::AppConfig,
    controller::{CompanionState, NotificationCard, TrayCommand, WebEvent, WidgetEvent},
    geometry::VirtualDesktop,
    hotkey::HotkeySpec,
    widget::WidgetState,
};
use pinlet_platform::{
    AppEvent, EventSink, GlobalHotkeyManager, PlatformCapabilities, PlatformPaths, UiHost,
};
use pinlet_ui::{SettingsChange, Theme};
use windows::{
    core::{w, PCWSTR},
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

use crate::{
    runtime::memtrim,
    system::{locale, theme},
    win_util::wstr::to_wide_nul,
};
use quick_toast::QuickToastWindow;
use settings_window::SettingsWindow;
use toast_card::NotificationCardWindow;
use url_prompt::UrlPromptWindow;

/// A shared UI-thread service used by the HAL and the native message loop.
#[derive(Clone)]
pub(crate) struct WindowsUi(Rc<RefCell<Host>>);

impl WindowsUi {
    pub(crate) fn new(sink: Arc<dyn EventSink>, warn: impl Fn(String) + 'static) -> Self {
        Self(Rc::new(RefCell::new(Host {
            sink,
            warn: Box::new(warn),
            caps: PlatformCapabilities::default(),
            web_runtime: None,
            companion_state: CompanionState::Off,
            settings: None,
            toast_card: None,
            quick_toast: None,
            url_prompt: None,
            paths: None,
            system_theme: Theme::light(),
            system_motion: true,
        })))
    }

    pub(crate) fn set_paths(&self, paths: PlatformPaths) {
        self.0.borrow_mut().paths = Some(paths);
    }

    pub(crate) fn set_capabilities(&self, mut caps: PlatformCapabilities) {
        let mut host = self.0.borrow_mut();
        if let Some(window) = &host.settings {
            window.set_window_capture_available(caps.window_bound_capture);
        }
        caps.web_widgets = cfg!(feature = "web");
        host.caps = caps;
    }

    pub(crate) fn set_preferences(&self, palette: Option<Theme>, motion: Option<bool>) {
        let mut host = self.0.borrow_mut();
        if let Some(palette) = palette {
            host.system_theme = palette;
        }
        if let Some(motion) = motion {
            host.system_motion = motion;
        }
        if let Some(window) = &host.settings {
            window.system_preferences(host.system_theme, host.system_motion);
        }
    }

    pub(crate) fn capture_registered_hotkey(&self, spec: HotkeySpec) -> bool {
        self.0
            .borrow()
            .settings
            .as_ref()
            .is_some_and(|window| window.capture_registered_hotkey(spec))
    }

    pub(crate) fn show_about(&self) {
        if let Some(window) = &self.0.borrow().settings {
            window.show_about();
        }
    }

    pub(crate) fn sync_autostart(&self, enabled: bool) {
        if let Some(window) = &self.0.borrow().settings {
            window.sync_autostart(enabled);
        }
    }

    pub(crate) fn show_quick_toast(&self, text: &str, swatch: Option<[u8; 3]>) -> bool {
        let mut host = self.0.borrow_mut();
        host.quick_toast = None;
        match QuickToastWindow::open(text, swatch) {
            Ok(window) => {
                host.quick_toast = Some(window);
                true
            }
            Err(_) => false,
        }
    }

    pub(crate) fn drain_actions(&self, hotkeys: &mut dyn GlobalHotkeyManager) {
        let mut host = self.0.borrow_mut();
        let Some(window) = &host.settings else { return };
        loop {
            let (changes, visibility) = window.take_changes();
            for action in visibility {
                host.sink.send(AppEvent::Tray(action));
            }
            if changes.is_empty() {
                break;
            }
            for change in changes {
                match change {
                    SettingsChange::Config(config) => {
                        window.edited_preferences(config.appearance.reduce_motion);
                        host.sink.send(AppEvent::SettingsChanged(config));
                    }
                    SettingsChange::SetLanguage(language) => {
                        host.sink.send(AppEvent::SetLanguage(language))
                    }
                    SettingsChange::SetExcludeFromCapture(excluded) => {
                        host.sink.send(AppEvent::SetExcludeFromCapture(excluded))
                    }
                    SettingsChange::WidgetAction(id, action) => host.sink.send(AppEvent::Widget {
                        id,
                        event: WidgetEvent::ContextAction(action),
                    }),
                    SettingsChange::CloseAllWidgets => {
                        host.sink.send(AppEvent::Tray(TrayCommand::CloseAllWidgets))
                    }
                    SettingsChange::ProbeWebRuntime => host.sink.send(AppEvent::Web(
                        pinlet_core::controller::WebEvent::ProbeRuntime,
                    )),
                    SettingsChange::ClearWebData => host.sink.send(AppEvent::Web(
                        pinlet_core::controller::WebEvent::ClearProfile,
                    )),
                    SettingsChange::OpenWebRuntimePage => host.sink.send(AppEvent::Web(
                        pinlet_core::controller::WebEvent::OpenRuntimePage,
                    )),
                    SettingsChange::OpenExtensionFolder => {
                        host.sink.send(AppEvent::Web(WebEvent::OpenExtensionFolder));
                    }
                    SettingsChange::ProbeHotkey(spec) => {
                        window.set_probe_result(spec, hotkeys.probe(spec))
                    }
                    SettingsChange::PickSaveDir => {
                        if let Some(hwnd) = window.hwnd().filter(|_| !window.is_closing()) {
                            match folder::pick(hwnd, locale::strings().screenshot_folder) {
                                Ok(Some(dir)) => window.set_save_dir(dir),
                                Ok(None) => {}
                                Err(error) => {
                                    (host.warn)(format!("Could not choose a save folder: {error}"))
                                }
                            }
                        }
                    }
                    SettingsChange::OpenSaveDir => {
                        let dir = window
                            .screenshot_dir()
                            .or_else(|| host.paths.as_ref().map(|p| p.default_save_dir.clone()));
                        if let Some(dir) = dir {
                            if let Err(error) = folder::open_dir_creating(&dir) {
                                (host.warn)(error);
                            }
                        }
                    }
                    SettingsChange::PickRecordingDir => {
                        if let Some(hwnd) = window.hwnd().filter(|_| !window.is_closing()) {
                            match folder::pick(hwnd, locale::strings().recording_folder) {
                                Ok(Some(dir)) => window.set_recording_dir(dir),
                                Ok(None) => {}
                                Err(error) => (host.warn)(format!(
                                    "Could not choose a recording folder: {error}"
                                )),
                            }
                        }
                    }
                    SettingsChange::OpenRecordingDir => {
                        let dir = window.recording_dir().or_else(|| {
                            host.paths.as_ref().map(|p| p.default_recording_dir.clone())
                        });
                        if let Some(dir) = dir {
                            if let Err(error) = folder::open_dir_creating(&dir) {
                                (host.warn)(error);
                            }
                        }
                    }
                }
            }
        }
        if let (Some(link), Some(hwnd)) = (window.take_repository_link(), window.hwnd()) {
            if let Ok(link) = to_wide_nul(link) {
                // SAFETY: This opens the configured repository after explicit activation.
                // The UTF-16 strings live through the shell call and the owner HWND is live.
                let handle = unsafe {
                    ShellExecuteW(
                        Some(hwnd),
                        w!("open"),
                        PCWSTR(link.as_ptr()),
                        PCWSTR::null(),
                        PCWSTR::null(),
                        SW_SHOWNORMAL,
                    )
                };
                if handle.0 as isize <= 32 {
                    (host.warn)("Could not open the Pinlet repository".into());
                }
            }
        }
        if window.is_closing() {
            host.close_settings();
        }
    }

    pub(crate) fn tick(&self, now: Instant, desktop: &VirtualDesktop) -> Option<Instant> {
        let mut host = self.0.borrow_mut();
        let settings = match host
            .settings
            .as_ref()
            .map(|window| window.tick(now, desktop))
        {
            Some(Ok(next)) => next,
            Some(Err(error)) => {
                (host.warn)(format!("Could not draw Pinlet Settings: {error}"));
                host.close_settings();
                None
            }
            None => None,
        };
        let toast = match host.toast_card.as_mut().and_then(|card| card.tick(now)) {
            Some(next) => Some(next),
            None => {
                host.toast_card = None;
                None
            }
        };
        let quick = match host.quick_toast.as_ref().and_then(|pill| pill.tick(now)) {
            Some(next) => Some(next),
            None => {
                host.quick_toast = None;
                None
            }
        };
        if host
            .url_prompt
            .as_ref()
            .is_some_and(UrlPromptWindow::is_closed)
        {
            host.url_prompt = None;
        }
        settings.into_iter().chain(toast).chain(quick).min()
    }

    pub(crate) fn shutdown(&self) {
        let mut host = self.0.borrow_mut();
        host.close_settings();
        host.toast_card = None;
        host.quick_toast = None;
        host.url_prompt = None;
    }
}

impl UiHost for WindowsUi {
    fn set_companion_state(&mut self, state: &CompanionState) {
        let mut host = self.0.borrow_mut();
        host.companion_state = state.clone();
        if let Some(window) = &host.settings {
            window.set_companion_state(state);
        }
    }

    fn set_web_runtime(&mut self, runtime: &pinlet_platform::web::WebRuntimeInfo) {
        let mut host = self.0.borrow_mut();
        host.web_runtime = Some(runtime.clone());
        if let Some(window) = &host.settings {
            window.set_web_runtime(runtime);
        }
    }

    fn open_settings(&mut self, config: AppConfig, widgets: Vec<WidgetState>) {
        let mut host = self.0.borrow_mut();
        if let Some(window) = &host.settings {
            window.set_widgets(widgets);
            window.focus();
            return;
        }
        host.system_theme = theme::app_theme().unwrap_or(host.system_theme);
        match SettingsWindow::create(
            config,
            widgets,
            &host.caps,
            host.system_theme,
            host.system_motion,
        ) {
            Ok(window) => {
                if let Some(runtime) = &host.web_runtime {
                    window.set_web_runtime(runtime);
                }
                window.set_companion_state(&host.companion_state);
                host.settings = Some(window);
            }
            Err(error) => {
                (host.warn)(format!("Could not open Pinlet Settings: {error}"));
                host.trim();
                host.sink.send(AppEvent::SettingsClosed);
            }
        }
    }

    fn update_settings_widgets(&mut self, widgets: Vec<WidgetState>) {
        if let Some(window) = &self.0.borrow().settings {
            window.set_widgets(widgets);
        }
    }

    fn close_settings(&mut self) {
        self.0.borrow_mut().close_settings();
    }

    fn is_settings_open(&self) -> bool {
        self.0
            .borrow()
            .settings
            .as_ref()
            .is_some_and(|window| !window.is_closing())
    }

    fn show_notification_card(&mut self, card: NotificationCard) {
        let mut host = self.0.borrow_mut();
        host.toast_card = None;
        match NotificationCardWindow::open(card) {
            Ok(window) => host.toast_card = Some(window),
            Err(error) => (host.warn)(format!("Could not open notification card: {error}")),
        }
    }

    fn open_url_prompt(&mut self) {
        let mut host = self.0.borrow_mut();
        host.url_prompt = None;
        match UrlPromptWindow::open(Arc::clone(&host.sink)) {
            Ok(window) => host.url_prompt = Some(window),
            Err(error) => {
                (host.warn)(format!("Could not open URL input dialog: {error}"));
                host.sink.send(AppEvent::Web(WebEvent::UrlPromptCancelled));
            }
        }
    }

    fn close_url_prompt(&mut self) {
        self.0.borrow_mut().url_prompt = None;
    }
}

struct Host {
    sink: Arc<dyn EventSink>,
    warn: Box<dyn Fn(String)>,
    caps: PlatformCapabilities,
    web_runtime: Option<pinlet_platform::web::WebRuntimeInfo>,
    companion_state: CompanionState,
    settings: Option<SettingsWindow>,
    toast_card: Option<NotificationCardWindow>,
    quick_toast: Option<QuickToastWindow>,
    url_prompt: Option<UrlPromptWindow>,
    paths: Option<PlatformPaths>,
    system_theme: Theme,
    system_motion: bool,
}

impl Host {
    fn close_settings(&mut self) {
        if let Some(window) = self.settings.take() {
            drop(window);
            self.trim();
            self.sink.send(AppEvent::SettingsClosed);
        }
    }

    fn trim(&self) {
        if let Err(error) = memtrim::trim() {
            (self.warn)(format!("Could not trim Pinlet UI working set: {error}"));
        }
    }
}
