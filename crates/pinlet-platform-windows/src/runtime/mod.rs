pub mod dpi;
pub mod memtrim;

pub(crate) mod animation;
pub(crate) mod hidden_window;
pub(crate) mod message_loop;
mod services;
mod single_instance;
pub(crate) mod waker;

#[cfg(test)]
mod live_tests;

use std::{cell::Cell, ops::ControlFlow, rc::Rc, sync::Arc, thread, time::Instant};

use crossbeam_channel::{unbounded, Receiver, Sender};
use pinlet_core::{
    config::CaptureBackendPref,
    controller::{SelectionOutcome, TrayCommand},
};
use pinlet_platform::{
    AppEvent, EventSink, GlobalHotkeyManager, Platform, PlatformCapabilities, PlatformPaths,
    StreamId, TrayService, UiWaker,
};

use crate::{
    autostart::WindowsAutostart,
    capture::{hub::CaptureHub, prefers_gdi, wgc_window::WindowCaptures, WindowsCapturer},
    clipboard::WindowsClipboard,
    hotkey::WindowsHotkeys,
    monitors::enumerate_monitors,
    overlay::{SelectionCrop, WindowsOverlay},
    system::{backdrop, motion, theme, wgc_access},
    tray::WindowsTray,
    ui_host::WindowsUi,
    win_util::raii::OwnedHandle,
};

use self::{
    hidden_window::{HiddenWindow, Signal},
    services::Shared,
    waker::WindowWaker,
};

pub fn web_picker_monitor() -> Result<pinlet_core::geometry::MonitorInfo, String> {
    crate::ui_host::window::cursor_monitor().map_err(|error| error.to_string())
}

/// UI-thread inputs handled by the app's shell executor.
pub enum ShellEvent {
    App(AppEvent),
    /// Delivered directly within the UI loop after teardown.
    SelectionFinished {
        outcome: SelectionOutcome,
        crop: Option<SelectionCrop>,
    },
    ToggleSettings,
    WindowCaptureAccess(Result<(), String>),
    RestartCapture,
    GraphicsRebuilt,
    WebProbeOpen(u32),
    WebProbeCompanion(bool),
    Warning(String),
    Tick,
}

struct EventQueue {
    sender: Sender<ShellEvent>,
    waker: Arc<WindowWaker>,
}

impl EventQueue {
    fn enqueue(&self, event: ShellEvent) {
        if self.sender.send(event).is_ok() {
            self.waker.wake();
        }
    }
}

impl EventSink for EventQueue {
    fn send(&self, event: AppEvent) {
        self.enqueue(ShellEvent::App(event));
    }
}

/// Owns this process's native shell on the calling UI thread.
pub struct WindowsShell {
    tray: Shared<WindowsTray>,
    hotkeys: Shared<WindowsHotkeys>,
    overlay: WindowsOverlay,
    ui: WindowsUi,
    capture: Arc<CaptureHub>,
    window_capture: Rc<WindowCaptures>,
    window_probe_started: Rc<Cell<bool>>,
    queue: Arc<EventQueue>,
    window: HiddenWindow,
    events: Receiver<ShellEvent>,
    _instance: OwnedHandle,
}

impl WindowsShell {
    /// A successful handoff to the existing instance returns `None`.
    pub fn start() -> Result<Option<Self>, String> {
        let Some(instance) = single_instance::acquire().map_err(|error| error.to_string())? else {
            return Ok(None);
        };
        let window = HiddenWindow::create().map_err(|error| error.to_string())?;
        let (callback, menu_owner) = window.handles().map_err(|error| error.to_string())?;
        let (sender, events) = unbounded();
        let waker = Arc::new(WindowWaker::new(callback));
        let capture = Arc::new(CaptureHub::new(Some(Arc::clone(&waker))));
        let window_capture = Rc::new(WindowCaptures::new(Some(Arc::clone(&waker))));
        let overlay_waker = Arc::clone(&waker);
        let queue = Arc::new(EventQueue { sender, waker });
        let sink: Arc<dyn EventSink> = queue.clone();
        let warnings = Arc::clone(&queue);
        let ui = WindowsUi::new(Arc::clone(&sink), move |message| {
            warnings.enqueue(ShellEvent::Warning(message));
        });
        Ok(Some(Self {
            tray: Shared::new(WindowsTray::new(callback, menu_owner, Arc::clone(&sink))),
            hotkeys: Shared::new(WindowsHotkeys::new(callback, Arc::clone(&sink))),
            overlay: WindowsOverlay::with_waker(sink, overlay_waker),
            ui,
            capture,
            window_capture,
            window_probe_started: Rc::default(),
            queue,
            window,
            events,
            _instance: instance,
        }))
    }

    pub fn request_quit() -> Result<(), String> {
        single_instance::request_quit().map_err(|error| error.to_string())
    }

    pub fn platform(&self, paths: PlatformPaths, build: u32) -> (Platform, Result<bool, String>) {
        self.platform_with_capture(paths, build, CaptureBackendPref::Auto)
    }

    pub fn platform_with_capture(
        &self,
        paths: PlatformPaths,
        build: u32,
        backend: CaptureBackendPref,
    ) -> (Platform, Result<bool, String>) {
        let winrt = if wgc_access::supported_build(build) {
            match wgc_access::WinRtScope::sta() {
                Ok(scope) => Some(scope),
                Err(error) => {
                    self.window_probe_started.set(true);
                    self.queue
                        .enqueue(ShellEvent::WindowCaptureAccess(Err(error.to_string())));
                    None
                }
            }
        } else {
            None
        };
        let capabilities = PlatformCapabilities {
            os_name: if build >= 22_000 {
                "Windows 11"
            } else {
                "Windows 10"
            }
            .into(),
            os_build: build,
            exclude_self_from_capture: true,
            system_backdrop_blur: backdrop::supports_acrylic(build),
            rounded_window_corners: build >= 22_000,
            max_capture_fps: if prefers_gdi(backend) { 5 } else { 60 },
            web_widgets: cfg!(feature = "web"),
            companion_ingress: false,
            ..PlatformCapabilities::default()
        };
        self.ui.set_paths(paths.clone());
        self.ui.set_capabilities(capabilities.clone());
        let autostart = WindowsAutostart::new(paths.exe_path.clone());
        let enabled = autostart.enabled();
        let desktop = enumerate_monitors().unwrap_or_else(|error| {
            self.queue.enqueue(ShellEvent::Warning(format!(
                "Could not enumerate displays at startup: {error}"
            )));
            Default::default()
        });
        #[cfg(feature = "web")]
        let web = crate::web_widget::WindowsWebEngine::new(paths.clone(), self.event_sink());
        #[cfg(feature = "web")]
        let web_picker = web.picker();
        let platform = Platform {
            capturer: Box::new(WindowsCapturer::with_hub(
                capabilities.clone(),
                backend,
                Arc::clone(&self.capture),
                Rc::clone(&self.window_capture),
                winrt,
            )),
            capabilities,
            hotkeys: Box::new(self.hotkeys.clone()),
            tray: Box::new(self.tray.clone()),
            autostart: Box::new(autostart),
            clipboard: Box::new(WindowsClipboard::new(self.window.clipboard_owner())),
            overlay: Box::new(self.overlay.clone()),
            ui: Box::new(self.ui.clone()),
            #[cfg(feature = "web")]
            web: Box::new(web),
            #[cfg(not(feature = "web"))]
            web: Box::new(pinlet_platform::NullWebEngine),
            paths,
            desktop,
            #[cfg(feature = "web")]
            web_picker: Box::new(web_picker),
            #[cfg(not(feature = "web"))]
            web_picker: Box::new(pinlet_platform::NullPicker),
            ingress: Box::new(pinlet_platform::NullIngress),
        };
        (platform, enabled)
    }

    /// Returns a UI-thread callback that queues the one-time access probe when a window can be captured.
    /// True means the caller will receive a WindowCaptureAccess event for this request.
    pub fn window_capture_probe(&self, build: u32) -> impl Fn() -> bool + 'static {
        let started = Rc::clone(&self.window_probe_started);
        let queue = Arc::clone(&self.queue);
        move || {
            if !wgc_access::supported_build(build) || started.replace(true) {
                return false;
            }
            let worker_queue = Arc::clone(&queue);
            if let Err(error) = thread::Builder::new()
                .name("pinlet-wgc-access".into())
                .spawn(move || {
                    worker_queue.enqueue(ShellEvent::WindowCaptureAccess(wgc_access::probe(build)));
                })
            {
                queue.enqueue(ShellEvent::WindowCaptureAccess(Err(error.to_string())));
            }
            true
        }
    }

    pub fn event_sink(&self) -> Arc<dyn EventSink> {
        self.queue.clone()
    }

    pub fn set_ui_preferences(&self, system_animations: Option<bool>) {
        self.ui
            .set_preferences(theme::app_theme().ok(), system_animations);
    }

    pub fn settings_autostart_sync(&self) -> impl Fn(bool) + 'static {
        let ui = self.ui.clone();
        move |enabled| ui.sync_autostart(enabled)
    }

    pub fn ui_waker(&self) -> Arc<dyn UiWaker> {
        self.queue.waker.clone()
    }

    /// Shares the UI thread widget registry for Windows-specific presentation work.
    pub fn widget_overlay(&self) -> WindowsOverlay {
        self.overlay.clone()
    }

    pub fn panic_tray_cleanup(&self) -> impl Fn() + Send + Sync + 'static {
        let waker = Arc::clone(&self.queue.waker);
        move || waker.with_window_on_panic(WindowsTray::remove_notification)
    }

    pub fn run(
        &mut self,
        platform: &mut Platform,
        mut on_event: impl FnMut(ShellEvent, &mut Platform) -> ControlFlow<i32, Option<Instant>>,
    ) -> Result<i32, String> {
        let mut frame_notices = Vec::new();
        let result = message_loop::run_with_ingress(|ingress_ready| {
            if ingress_ready {
                platform.ingress.on_signaled();
            }
            self.route_signals(platform, &mut frame_notices);
            self.ui.drain_actions(platform.hotkeys.as_mut());
            for event in self.events.try_iter() {
                if let ShellEvent::WindowCaptureAccess(result) = &event {
                    self.update_window_capture_access(platform, result.is_ok());
                }
                if matches!(
                    event,
                    ShellEvent::App(AppEvent::QuitRequested | AppEvent::Tray(TrayCommand::Quit))
                ) {
                    self.capture.shutdown();
                }
                let about = matches!(event, ShellEvent::App(AppEvent::Tray(TrayCommand::About)));
                on_event(event, platform)?;
                if about {
                    self.ui.show_about();
                }
            }
            for id in frame_notices.drain(..) {
                let texture = self
                    .window_capture
                    .take_frame(id)
                    .or_else(|| self.capture.take_frame(id));
                if let Some(texture) = texture {
                    self.overlay.present_live_frame(id, texture);
                }
            }
            if let Some((outcome, crop)) = self.overlay.poll_selection() {
                platform.hotkeys.unregister_temporary_escape();
                if let Err(error) = memtrim::trim() {
                    on_event(
                        ShellEvent::Warning(format!("Could not trim after selection: {error}")),
                        platform,
                    )?;
                }
                on_event(ShellEvent::SelectionFinished { outcome, crop }, platform)?;
                if let Some(toast) = self.overlay.take_quick_toast() {
                    if !self.ui.show_quick_toast(&toast.message, toast.swatch) {
                        platform
                            .tray
                            .toast(pinlet_platform::ToastKind::Info, &toast.message);
                    }
                }
            }
            if let Some(outcome) = self.overlay.poll_screen_annotate(&mut |enable| {
                if enable {
                    let _ = platform.hotkeys.register_temporary_escape();
                } else {
                    platform.hotkeys.unregister_temporary_escape();
                }
            }) {
                platform.hotkeys.unregister_temporary_escape();
                if let Err(error) = memtrim::trim() {
                    on_event(
                        ShellEvent::Warning(format!(
                            "Could not trim after screen annotate: {error}"
                        )),
                        platform,
                    )?;
                }
                on_event(ShellEvent::App(AppEvent::ScreenAnnotate(outcome)), platform)?;
                if let Some(toast) = self.overlay.take_quick_toast() {
                    if !self.ui.show_quick_toast(&toast.message, toast.swatch) {
                        platform
                            .tray
                            .toast(pinlet_platform::ToastKind::Info, &toast.message);
                    }
                }
            }
            if let Some(outcome) = self.overlay.poll_scroll_capture() {
                platform.hotkeys.unregister_temporary_escape();
                if let Err(error) = memtrim::trim() {
                    on_event(
                        ShellEvent::Warning(format!(
                            "Could not trim after scroll capture: {error}"
                        )),
                        platform,
                    )?;
                }
                on_event(ShellEvent::App(AppEvent::ScrollCapture(outcome)), platform)?;
            }
            let shortcut = self.hotkeys.0.borrow().widget_shortcuts().click_through;
            let mut menu_opened = false;
            let action = self.overlay.show_widget_menu(shortcut, || {
                menu_opened = true;
                self.capture.set_widget_menu_open(true);
            });
            // Export and freeze actions see the crop that preceded the native popup.
            let menu_result = action.map(|event| on_event(ShellEvent::App(event), platform));
            if menu_opened {
                self.capture.set_widget_menu_open(false);
            }
            if let Some(result) = menu_result {
                result?;
            }
            if let Some(reason) = self.window_capture.take_revocation() {
                self.update_window_capture_access(platform, false);
                on_event(ShellEvent::WindowCaptureAccess(Err(reason)), platform)?;
            }
            platform.web.set_click_through_shortcut(shortcut);
            let now = Instant::now();
            platform.web.on_timer(now);
            platform.ingress.on_timer(now);
            let deadline = on_event(ShellEvent::Tick, platform)?;
            ControlFlow::Continue((
                deadline
                    .into_iter()
                    .chain(platform.web.next_deadline())
                    .chain(platform.ingress.next_deadline())
                    .chain(self.ui.tick(Instant::now(), &platform.desktop))
                    .chain(self.overlay.next_deadline())
                    .chain(self.window_capture.tick(Instant::now()))
                    .chain(self.capture.poll_device_loss())
                    .min(),
                platform.ingress.wait_handle(),
            ))
        });
        self.ui.shutdown();
        self.capture.shutdown();
        if self.overlay.discard_selection()
            || self.overlay.discard_screen_annotate()
            || self.overlay.discard_scroll_capture()
        {
            platform.hotkeys.unregister_temporary_escape();
            let _ = memtrim::trim();
        }
        result.map_err(|error| error.to_string())
    }

    fn update_window_capture_access(&self, platform: &mut Platform, permitted: bool) {
        self.window_capture.set_permitted(permitted);
        platform.capabilities.window_bound_capture = permitted;
        self.ui.set_capabilities(platform.capabilities.clone());
    }

    fn route_signals(&mut self, platform: &mut Platform, frame_notices: &mut Vec<StreamId>) {
        let mut restart_capture = false;
        let mut reopen_outputs = false;
        let mut refresh_displays = false;
        while let Some(signal) = self.window.next_signal() {
            match signal {
                Signal::Hotkey(id) => {
                    let spec = self.hotkeys.0.borrow().registered_spec(id);
                    if spec.is_some_and(|spec| self.ui.capture_registered_hotkey(spec)) {
                        continue;
                    }
                    if self.hotkeys.0.borrow().dispatch(id) {
                        self.overlay.request_cancel();
                    }
                }
                Signal::Tray(wparam, lparam) => {
                    let shortcuts = self.hotkeys.0.borrow().widget_shortcuts();
                    if self
                        .tray
                        .0
                        .borrow_mut()
                        .handle_callback(wparam, lparam, shortcuts)
                    {
                        self.queue.enqueue(ShellEvent::ToggleSettings);
                    }
                }
                Signal::TaskbarCreated => {
                    if let Err(error) = self.tray.0.borrow_mut().taskbar_created() {
                        self.queue.enqueue(ShellEvent::Warning(format!(
                            "Could not restore the tray icon: {error}"
                        )));
                    }
                    refresh_displays = true;
                }
                Signal::DisplaysChanged => refresh_displays = true,
                Signal::PreferencesChanged => {
                    let animations = motion::animations_enabled().ok();
                    self.ui.set_preferences(theme::app_theme().ok(), animations);
                }
                Signal::DisplayModeChanged => reopen_outputs = true,
                Signal::RestartCapture => restart_capture = true,
                Signal::Frame(id) => frame_notices.push(id),
                Signal::RebuildGfx => self.rebuild_graphics(),
                Signal::SecondInstance => self.queue.send(AppEvent::SecondInstanceLaunched),
                Signal::WebProbeOpen(count) => self.queue.enqueue(ShellEvent::WebProbeOpen(count)),
                Signal::WebProbeCompanion(enabled) => {
                    self.queue.enqueue(ShellEvent::WebProbeCompanion(enabled));
                }
                Signal::Quit => self.queue.send(AppEvent::QuitRequested),
                Signal::Warning(message) => self.queue.enqueue(ShellEvent::Warning(message)),
            }
        }
        if restart_capture || reopen_outputs {
            self.capture.restart_outputs();
        }
        if refresh_displays || reopen_outputs || restart_capture {
            self.refresh_desktop(platform, reopen_outputs);
        }
        if restart_capture {
            self.queue.enqueue(ShellEvent::RestartCapture);
        }
    }

    fn rebuild_graphics(&self) {
        match self.capture.rebuild_lost_device() {
            Ok(Some(device)) => {
                self.overlay.rebuild_graphics(&device);
                self.queue.enqueue(ShellEvent::GraphicsRebuilt);
            }
            Ok(None) => {}
            Err(error) => self.queue.enqueue(ShellEvent::Warning(format!(
                "Could not rebuild the graphics device: {error}"
            ))),
        }
    }

    fn refresh_desktop(&self, platform: &mut Platform, mode_changed: bool) {
        match platform.capturer.enumerate_monitors() {
            // A 180° rotation can leave all VirtualDesktop fields unchanged.
            Ok(desktop) if mode_changed || desktop != platform.desktop => {
                platform.desktop = desktop.clone();
                self.queue.send(AppEvent::DisplaysChanged(desktop));
            }
            Ok(_) => {}
            Err(error) => {
                self.queue.enqueue(ShellEvent::Warning(format!(
                    "Could not refresh display layout: {error}"
                )));
            }
        }
    }
}

pub fn open_web_url(url: &pinlet_core::web::WebUrl) -> Result<(), String> {
    #[cfg(feature = "web")]
    {
        crate::web_widget::host_nav::open_external(url)
    }
    #[cfg(not(feature = "web"))]
    {
        let _ = url;
        Err("Web widgets are unavailable".into())
    }
}

impl Drop for WindowsShell {
    fn drop(&mut self) {
        self.capture.shutdown();
        self.ui.shutdown();
        self.queue.waker.disconnect();
        self.tray.remove();
        self.hotkeys.unregister_all();
    }
}
