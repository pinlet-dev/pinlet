mod input;

use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Instant};

use pinlet_core::{
    config::{AppConfig, ReduceMotion},
    controller::TrayCommand,
    geometry::VirtualDesktop,
    hotkey::HotkeySpec,
    widget::WidgetState,
};
use pinlet_platform::{HotkeyError, PlatformCapabilities};
use pinlet_ui::{SettingsChange, SettingsUi, Theme, UiInput};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::{E_FAIL, HWND},
        UI::WindowsAndMessaging::{
            GetForegroundWindow, WNDCLASS_STYLES, WS_EX_NOREDIRECTIONBITMAP, WS_MINIMIZEBOX,
            WS_POPUP, WS_THICKFRAME,
        },
    },
};

use crate::{
    gfx::WindowSurface,
    runtime::animation::FrameCadence,
    system::{backdrop, locale},
    win_util::wndclass::{WindowClass, WindowOptions},
};

use super::window;

static CLASS: WindowClass = WindowClass::new("PinletSettings", WNDCLASS_STYLES(0))
    .with_arrow_cursor()
    .with_app_icon()
    .with_capture_affinity();
const MIN_WIDTH: f32 = 640.0;
const MIN_HEIGHT: f32 = 460.0;

pub(super) struct SettingsWindow {
    state: Rc<RefCell<Option<State>>>,
}

impl SettingsWindow {
    pub(super) fn set_window_capture_available(&self, available: bool) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.ui.set_window_capture_available(available);
        }
    }

    pub(super) fn create(
        config: AppConfig,
        widgets: Vec<WidgetState>,
        caps: &PlatformCapabilities,
        theme: Theme,
        system_motion: bool,
    ) -> Result<Self> {
        let monitor = window::cursor_monitor()?;
        let frame = window::centered(monitor.work_area, monitor.dpi, 760.0, 540.0);
        let state = Rc::default();
        let window = CLASS.create(
            WindowOptions {
                title: locale::strings().settings_title,
                frame,
                style: WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX,
                extended_style: WS_EX_NOREDIRECTIONBITMAP,
                owner: None,
            },
            input::Procedure::new(Rc::downgrade(&state)),
        )?;
        let hwnd = window
            .as_raw()
            .ok_or_else(|| Error::new(E_FAIL, "Settings HWND was destroyed"))?;
        let motion = config.appearance.reduce_motion;
        let mut ui = SettingsUi::new_localized(config, widgets, theme, caps, locale::resolved());
        let dark = uses_dark(ui.theme());
        let blur = backdrop::apply(hwnd, caps, dark);
        ui.set_backdrop_blur(blur);
        let mut settings = State {
            surface: window::create_surface(window)?,
            ui,
            motion,
            system_motion,
            build: caps.os_build,
            dark,
            blur,
            dirty: true,
            minimized: false,
            closing: false,
            interactive_resize: false,
            error: None,
            start: Instant::now(),
            cadence: FrameCadence::new(Instant::now(), monitor.refresh_hz),
        };
        settings.draw()?;
        state.replace(Some(settings));
        window::show(hwnd, false);
        Ok(Self { state })
    }

    pub(super) fn hwnd(&self) -> Option<HWND> {
        self.state.borrow().as_ref()?.surface.hwnd()
    }

    pub(super) fn focus(&self) {
        if let Some(hwnd) = self.hwnd() {
            window::show(hwnd, true);
        }
    }

    pub(super) fn set_widgets(&self, widgets: Vec<WidgetState>) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.ui.set_widgets(widgets);
            if state
                .ui
                .set_language(locale::preference(), locale::resolved())
            {
                if let Some(hwnd) = state.surface.hwnd() {
                    let _ = window::set_title(hwnd, locale::strings().settings_title);
                }
            }
        }
    }

    pub(super) fn set_web_runtime(&self, runtime: &pinlet_platform::web::WebRuntimeInfo) {
        use pinlet_platform::web::WebRuntimeInfo;
        use pinlet_ui::settings::WebRuntimeStatus;
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.ui.set_web_runtime(match runtime {
                WebRuntimeInfo::Available { version } => {
                    WebRuntimeStatus::Available(version.clone())
                }
                WebRuntimeInfo::Missing => WebRuntimeStatus::Missing,
                WebRuntimeInfo::Disabled => WebRuntimeStatus::Disabled,
            });
        }
    }

    pub(super) fn set_companion_state(&self, companion: &pinlet_core::controller::CompanionState) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.ui.set_companion_state(companion.clone());
        }
    }

    pub(super) fn show_about(&self) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.ui.show_about();
        }
    }

    pub(super) fn sync_autostart(&self, enabled: bool) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.ui.sync_autostart(enabled);
        }
    }

    pub(super) fn take_repository_link(&self) -> Option<&'static str> {
        self.state.borrow_mut().as_mut()?.ui.take_repository_link()
    }

    pub(super) fn is_closing(&self) -> bool {
        self.state
            .borrow()
            .as_ref()
            .is_none_or(|state| state.closing || state.surface.hwnd().is_none())
    }

    pub(super) fn take_changes(&self) -> (Vec<SettingsChange>, Vec<TrayCommand>) {
        let mut state = self.state.borrow_mut();
        let Some(state) = state.as_mut() else {
            return (Vec::new(), Vec::new());
        };
        (state.ui.take_changes(), state.ui.take_visibility_actions())
    }

    pub(super) fn set_save_dir(&self, dir: PathBuf) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.ui.set_save_dir(dir);
        }
    }

    pub(super) fn set_recording_dir(&self, dir: PathBuf) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.ui.set_recording_dir(dir);
        }
    }

    pub(super) fn screenshot_dir(&self) -> Option<PathBuf> {
        self.state
            .borrow()
            .as_ref()?
            .ui
            .config()
            .export
            .save_dir
            .clone()
    }

    pub(super) fn recording_dir(&self) -> Option<PathBuf> {
        self.state
            .borrow()
            .as_ref()?
            .ui
            .config()
            .recording
            .save_dir
            .clone()
    }

    pub(super) fn set_probe_result(
        &self,
        spec: HotkeySpec,
        result: std::result::Result<(), HotkeyError>,
    ) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.ui.set_hotkey_probe_result(spec, result);
        }
    }

    pub(super) fn system_preferences(&self, theme: Theme, animations: bool) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.system_motion = animations;
            state.ui.set_system_theme(theme);
            state.refresh_preferences();
        }
    }

    pub(super) fn edited_preferences(&self, motion: ReduceMotion) {
        if let Some(state) = self.state.borrow_mut().as_mut() {
            state.motion = motion;
            state.refresh_preferences();
        }
    }

    pub(super) fn capture_registered_hotkey(&self, spec: HotkeySpec) -> bool {
        let mut state = self.state.borrow_mut();
        let Some(state) = state.as_mut() else {
            return false;
        };
        let Some(hwnd) = state.surface.hwnd() else {
            return false;
        };
        // SAFETY: This query reads the foreground HWND without borrowing native memory.
        if unsafe { GetForegroundWindow() } != hwnd || !state.ui.is_editing_hotkey() {
            return false;
        }
        state.input(
            hwnd,
            UiInput::KeyDown {
                key: spec.key,
                modifiers: spec.modifiers,
                repeat: false,
            },
        );
        true
    }

    pub(super) fn tick(&self, now: Instant, desktop: &VirtualDesktop) -> Result<Option<Instant>> {
        let mut state = self.state.borrow_mut();
        let Some(state) = state.as_mut() else {
            return Ok(None);
        };
        if let Some(error) = state.error.take() {
            return Err(error);
        }
        let Some(hwnd) = state.surface.hwnd() else {
            return Ok(None);
        };
        if state.minimized || state.closing {
            return Ok(None);
        }
        if let Some(hz) = window::refresh_rate(hwnd, desktop) {
            state.cadence.set_rate(now, hz);
        }
        let was_animating = state.ui.is_animating();
        // Sample active tweens only when a frame is due. Callbacks can still dirty a frame immediately.
        if now >= state.cadence.deadline() || !was_animating {
            state.advance(now);
        }
        if state.dirty {
            state.draw()?;
            state.cadence.advance(now);
        }
        Ok(state.ui.is_animating().then(|| state.cadence.deadline()))
    }
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        let state = self.state.borrow_mut().take();
        drop(state);
    }
}

struct State {
    surface: WindowSurface,
    ui: SettingsUi,
    motion: ReduceMotion,
    system_motion: bool,
    build: u32,
    dark: bool,
    blur: bool,
    dirty: bool,
    minimized: bool,
    closing: bool,
    interactive_resize: bool,
    error: Option<Error>,
    start: Instant,
    cadence: FrameCadence,
}

impl State {
    fn input(&mut self, hwnd: HWND, input: UiInput) -> Option<pinlet_ui::UiCursor> {
        let (size, _) = window::dips(hwnd).ok()?;
        self.advance(Instant::now());
        let response = self.ui.handle_input(input, size);
        self.dirty |= response.redraw;
        if !self.allows_motion() {
            self.dirty |= self.ui.finish_animations();
        }
        self.closing |= self.ui.take_close_requested();
        Some(response.cursor)
    }

    fn allows_motion(&self) -> bool {
        match self.motion {
            ReduceMotion::System => self.system_motion,
            ReduceMotion::Always => false,
            ReduceMotion::Never => true,
        }
    }

    fn advance(&mut self, now: Instant) {
        self.dirty |= self.ui.tick(u64::from(window::now_ms(now, self.start)));
    }

    fn refresh_preferences(&mut self) {
        let dark = uses_dark(self.ui.theme());
        if self.dark != dark {
            if let Some(hwnd) = self.surface.hwnd() {
                backdrop::set_dark(hwnd, self.build, dark);
            }
            self.dark = dark;
            self.dirty = true;
        }
        if !self.allows_motion() {
            self.dirty |= self.ui.finish_animations();
        }
    }

    fn draw(&mut self) -> Result<()> {
        let Some(hwnd) = self.surface.hwnd() else {
            return Ok(());
        };
        let size = window::size(hwnd)?;
        self.dirty = false;
        if size.is_empty() {
            return Ok(());
        }
        if size != self.surface.size() {
            self.surface.resize(size)?;
        }
        let (dips, scale) = window::dips(hwnd)?;
        if !self.blur {
            self.surface
                .set_rounded_clip(pinlet_ui::theme::radius::SM * scale)?;
        }
        let mut draw = self.surface.begin_draw()?;
        let mut painter = draw.painter();
        self.ui.paint(&mut painter, dips);
        painter.finish()?;
        draw.end_draw()?;
        self.surface.present()
    }

    fn draw_during_resize(&mut self) {
        if !self.minimized && self.error.is_none() {
            self.error = self.draw().err();
        }
    }
}

fn uses_dark(theme: Theme) -> bool {
    theme.surface == Theme::dark().surface
}
