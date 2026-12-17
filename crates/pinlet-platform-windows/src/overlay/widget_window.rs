use std::{
    cell::{Cell, RefCell},
    mem::size_of_val,
    ptr,
    rc::Rc,
    sync::Arc,
};

use pinlet_core::{
    geometry::{PhysPoint, PhysSize, ScreenRect},
    image::CpuImage,
    widget::{DesktopWidgetKind, Interaction, Opacity, SourceHealth},
};
use pinlet_platform::{overlay::WidgetWindowSpec, EventSink, OverlayError, WidgetPatch};
use windows::{
    core::{Error, Result, PCWSTR},
    Win32::{
        Foundation::{
            GetLastError, SetLastError, COLORREF, ERROR_INVALID_WINDOW_HANDLE, ERROR_SUCCESS,
            E_FAIL, E_INVALIDARG, HWND, RECT,
        },
        Graphics::{
            Dwm::{
                DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
                DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUNDSMALL,
            },
            Gdi::SetWindowRgn,
        },
        UI::WindowsAndMessaging::{
            GetClientRect, GetWindowLongPtrW, GetWindowRect, IsWindowVisible,
            SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
            ShowWindow, CS_DBLCLKS, GWL_EXSTYLE, LWA_ALPHA, SWP_FRAMECHANGED, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNA,
            WS_CLIPCHILDREN, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_THICKFRAME,
        },
    },
};

use crate::{
    gfx::GfxDevice,
    monitors::screen_rect,
    runtime::dpi::window_dpi,
    system::{capture_affinity, os_version::windows_build},
    win_util::{
        raii::{OwnedHwnd, OwnedRegion},
        set_window_always_on_top,
        wndclass::{WindowClass, WindowOptions},
        wstr::to_wide_nul,
    },
};

use super::{
    annotate::AnnotationCanvas, context_menu::MenuState, widget_proc::WidgetProcedure,
    widget_render::WidgetRenderer,
};

mod graphics;

static WIDGET_CLASS: WindowClass = WindowClass::new("PinletWidget", CS_DBLCLKS)
    .with_arrow_cursor()
    .with_app_icon()
    .with_capture_affinity();

/// UI-thread owner of a native widget and its crop-sized composition surface.
/// The event sink receives input, and patches apply the resulting presentation changes.
pub struct WidgetWindow {
    view: Rc<RefCell<WidgetView>>,
    window: Rc<OwnedHwnd>,
    click_through: Cell<Option<ClickThroughBackend>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClickThroughBackend {
    Layered,
    EmptyRegion,
}

impl WidgetWindow {
    pub(super) fn refresh_language(&self) -> Result<()> {
        self.view.borrow_mut().redraw()
    }

    pub(super) fn raw_hwnd(&self) -> Option<HWND> {
        self.window.as_raw()
    }

    pub(super) fn toggle_annotate(&self) -> bool {
        let mut view = self.view.borrow_mut();
        if view.live || view.window_monitor || view.interaction == Interaction::ClickThrough {
            return false;
        }
        view.annotations.toggle();
        let _ = view.redraw();
        true
    }

    /// Draws any cached image before showing the widget. A live widget can wait for its first frame.
    pub fn create(
        spec: WidgetWindowSpec,
        sink: Arc<dyn EventSink>,
    ) -> std::result::Result<Self, OverlayError> {
        let WidgetWindowSpec {
            state,
            initial_image,
            ..
        } = spec;
        if initial_image
            .as_ref()
            .is_some_and(|image| image.size.is_empty() || image.size != state.source_size)
            || (initial_image.is_none() && !state.is_live())
        {
            return Err(OverlayError::Gpu(
                "Widget needs an image at its source size".into(),
            ));
        }
        native_rect(state.frame).ok_or_else(|| window_error(invalid_frame()))?;
        let is_monitor = state.desktop_kind() == Some(DesktopWidgetKind::WindowMonitor);
        let view = Rc::new(RefCell::new(WidgetView {
            renderer: None,
            interaction: Interaction::Normal,
            lock_aspect: state.lock_aspect || is_monitor,
            live: state.is_live(),
            window_monitor: is_monitor,
            source_cloaked: false,
            monitor_frozen: false,
            source_aspect: state.source_size.aspect().unwrap_or(1.0),
            use_composition_clip: false,
            opacity: state.opacity,
            always_on_top: state.always_on_top,
            context_anchor: None,
            health: state.health,
            dpi: 96,
            hovered: false,
            interactive: false,
            annotations: AnnotationCanvas::default(),
        }));
        let mut extended_style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
        if state.always_on_top {
            extended_style |= WS_EX_TOPMOST;
        }
        let window = WIDGET_CLASS
            .create(
                WindowOptions {
                    title: &state.title,
                    frame: state.frame,
                    style: WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN,
                    extended_style,
                    owner: None,
                },
                WidgetProcedure::new(state.id, sink, Rc::downgrade(&view)),
            )
            .map_err(window_error)?;
        let widget = Self {
            view,
            window: Rc::new(window),
            click_through: Cell::new(None),
        };
        let hwnd = widget.hwnd()?;
        place_initial_frame(hwnd, state.frame).map_err(window_error)?;

        {
            let mut view = widget.view.borrow_mut();
            if let Some(dpi) = window_dpi(hwnd) {
                view.dpi = dpi;
            }
            view.use_composition_clip = !enable_system_corners(hwnd);
            let gfx = GfxDevice::acquire().map_err(gpu_error)?;
            let mut renderer = widget
                .new_renderer(&view, gfx, state.frame.size())
                .map_err(gpu_error)?;
            if let Some(image) = initial_image {
                renderer.upload_image(&image).map_err(gpu_error)?;
            }
            view.renderer = Some(renderer);
            view.redraw().map_err(gpu_error)?;
        }
        if !state.always_on_top {
            set_window_always_on_top(hwnd, false).map_err(window_error)?;
        }
        widget.set_interaction(hwnd, state.interaction)?;
        if state.visible {
            show(hwnd, true);
        }
        Ok(widget)
    }

    /// Updates the window on its owning thread. Opacity-only patches do not redraw the bitmap.
    pub fn apply_patch(&self, patch: WidgetPatch) -> std::result::Result<(), OverlayError> {
        let hwnd = self.hwnd()?;
        if let Some(interaction) = patch.interaction {
            self.set_interaction(hwnd, interaction)?;
        }
        if let Some(frame) = patch.frame {
            set_frame(hwnd, frame).map_err(window_error)?;
        }
        if let Some(topmost) = patch.always_on_top {
            set_window_always_on_top(hwnd, topmost).map_err(window_error)?;
        }
        if let Some(title) = patch.title {
            let title = to_wide_nul(&title).map_err(window_error)?;
            // SAFETY: The title is NUL-terminated and lives through the call on our window.
            unsafe { SetWindowTextW(hwnd, PCWSTR(title.as_ptr())) }.map_err(window_error)?;
        }
        {
            let mut view = self.view.borrow_mut();
            if let Some(locked) = patch.lock_aspect {
                view.lock_aspect = locked;
            }
            if let Some(opacity) = patch.opacity {
                if let Some(renderer) = &view.renderer {
                    renderer.set_opacity(opacity.get()).map_err(gpu_error)?;
                }
                view.opacity = opacity;
            }
            if let Some(topmost) = patch.always_on_top {
                view.always_on_top = topmost;
            }
            if patch.mode_snapshot_freeze {
                view.live = false;
            }
            if let Some(cloaked) = patch.source_cloaked {
                view.source_cloaked = cloaked;
            }
            if let Some(frozen) = patch.monitor_frozen {
                view.monitor_frozen = frozen;
            }
            let mut redraw = patch.mode_snapshot_freeze;
            if let Some(health) = patch.health {
                redraw |= view.health != health;
                view.health = health;
            }
            if redraw {
                view.redraw().map_err(gpu_error)?;
            }
        }
        if let Some(visible) = patch.visible {
            show(hwnd, visible);
            if visible {
                self.view.borrow_mut().redraw().map_err(gpu_error)?;
            }
        }
        Ok(())
    }

    pub(super) fn read_image(&self) -> std::result::Result<CpuImage, OverlayError> {
        let view = self.view.borrow();
        let renderer = view
            .renderer
            .as_ref()
            .ok_or_else(|| OverlayError::Gpu("The widget no longer has a texture".into()))?;
        let mut image = renderer.read_image().map_err(gpu_error)?;
        view.annotations.rasterize_onto(&mut image);
        Ok(image)
    }

    pub(super) fn take_context_menu(&self) -> Option<(HWND, PhysPoint, MenuState)> {
        let mut view = self.view.borrow_mut();
        let anchor = view.context_anchor.take()?;
        let hwnd = self.window.as_raw()?;
        // SAFETY: This HWND is still tracked by the window's owning UI thread.
        let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
        if !visible || view.interaction == Interaction::ClickThrough {
            return None;
        }
        Some((
            hwnd,
            anchor,
            MenuState {
                live: view.live,
                paused: view.health == SourceHealth::PausedByUser,
                always_on_top: view.always_on_top,
                opacity: view.opacity,
                interaction: view.interaction,
                window_monitor: view.window_monitor,
                source_cloaked: view.source_cloaked,
                monitor_frozen: view.monitor_frozen,
            },
        ))
    }

    fn hwnd(&self) -> std::result::Result<HWND, OverlayError> {
        live_hwnd(&self.window).map_err(window_error)
    }

    fn set_interaction(
        &self,
        hwnd: HWND,
        interaction: Interaction,
    ) -> std::result::Result<(), OverlayError> {
        let backend = match (self.click_through.get(), interaction) {
            (None, Interaction::ClickThrough) => {
                Some(enable_click_through(hwnd).map_err(window_error)?)
            }
            (Some(backend), Interaction::Normal | Interaction::Locked) => {
                disable_click_through(hwnd, backend).map_err(window_error)?;
                None
            }
            (backend, _) => backend,
        };
        self.click_through.set(backend);
        let mut view = self.view.borrow_mut();
        view.interaction = interaction;
        if interaction == Interaction::ClickThrough {
            view.set_hover(false).map_err(gpu_error)?;
        }
        Ok(())
    }
}

pub(super) struct WidgetView {
    pub(super) renderer: Option<WidgetRenderer>,
    pub(super) interaction: Interaction,
    pub(super) lock_aspect: bool,
    pub(super) dpi: u32,
    pub(super) interactive: bool,
    pub(super) context_anchor: Option<PhysPoint>,
    pub(super) live: bool,
    pub(super) window_monitor: bool,
    pub(super) source_cloaked: bool,
    pub(super) monitor_frozen: bool,
    pub(super) source_aspect: f32,
    pub(super) use_composition_clip: bool,
    pub(super) opacity: Opacity,
    pub(super) always_on_top: bool,
    pub(super) health: SourceHealth,
    pub(super) hovered: bool,
    pub(super) annotations: AnnotationCanvas,
}

impl WidgetView {
    pub(super) fn redraw(&mut self) -> Result<()> {
        if let Some(renderer) = &mut self.renderer {
            renderer.draw(
                self.dpi,
                self.interactive || self.window_monitor,
                self.hovered,
                self.window_monitor,
                &self.health,
                &self.annotations,
            )?;
        }
        Ok(())
    }

    pub(super) fn sync_client_size(&mut self, hwnd: HWND) -> Result<()> {
        let Some(renderer) = &mut self.renderer else {
            return Ok(());
        };
        let client = client_size(hwnd)?;
        if !client.is_empty() && client != renderer.size() {
            renderer.resize(client)?;
            self.redraw()?;
        }
        Ok(())
    }

    pub(super) fn set_hover(&mut self, hovered: bool) -> Result<()> {
        if self.hovered != hovered {
            self.hovered = hovered;
            self.redraw()?;
        }
        Ok(())
    }
}

fn live_hwnd(window: &OwnedHwnd) -> Result<HWND> {
    window
        .as_raw()
        .ok_or_else(|| Error::from_hresult(ERROR_INVALID_WINDOW_HANDLE.to_hresult()))
}

fn client_size(hwnd: HWND) -> Result<PhysSize> {
    let mut client = RECT::default();
    // SAFETY: The caller has a live HWND and client is a writable RECT.
    unsafe { GetClientRect(hwnd, &mut client) }?;
    screen_rect(client)
        .ok_or_else(invalid_frame)
        .map(|rect| rect.size())
}

pub(crate) fn window_frame(hwnd: HWND) -> Result<ScreenRect> {
    let mut rect = RECT::default();
    // SAFETY: rect is writable for this synchronous geometry query on our window.
    unsafe { GetWindowRect(hwnd, &mut rect) }?;
    screen_rect(rect).ok_or_else(invalid_frame)
}

pub(crate) fn native_rect(frame: ScreenRect) -> Option<RECT> {
    if frame.is_empty() || frame.w > i32::MAX as u32 || frame.h > i32::MAX as u32 {
        return None;
    }
    Some(RECT {
        left: frame.x,
        top: frame.y,
        right: i32::try_from(frame.right()).ok()?,
        bottom: i32::try_from(frame.bottom()).ok()?,
    })
}

pub(crate) fn place_initial_frame(hwnd: HWND, frame: ScreenRect) -> Result<()> {
    set_frame(hwnd, frame)?;
    let actual = window_frame(hwnd)?;
    if actual != frame {
        eprintln!("Pinlet widget placement changed from {frame:?} to {actual:?}; retrying");
        set_frame(hwnd, frame)?;
        let actual = window_frame(hwnd)?;
        if actual != frame {
            return Err(Error::new(
                E_FAIL,
                format!("Widget placement requested {frame:?}, received {actual:?}"),
            ));
        }
    }
    Ok(())
}

pub(crate) fn set_frame(hwnd: HWND, frame: ScreenRect) -> Result<()> {
    let rect = native_rect(frame).ok_or_else(invalid_frame)?;
    // Skip the default WINDOWPOSCHANGING min-track clamp for exact pins, zoom and reset.
    // The native drag loop still enforces the 32 px minimum via WM_GETMINMAXINFO.
    // SAFETY: The position and dimensions are checked Win32 physical pixels for our live window.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSENDCHANGING,
        )
    }
}

pub(crate) fn enable_system_corners(hwnd: HWND) -> bool {
    if windows_build().is_ok_and(|build| build >= 22_000) {
        // Keep the OS corner mask, but let the widget renderer own its only border.
        let no_border = COLORREF(DWMWA_COLOR_NONE);
        // SAFETY: This attribute reads one COLORREF for a live HWND on Windows 11.
        let border_result = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                ptr::from_ref(&no_border).cast(),
                size_of_val(&no_border) as u32,
            )
        };
        if let Err(error) = border_result {
            eprintln!("Pinlet could not suppress the system widget border: {error}");
        }

        let preference = DWMWCP_ROUNDSMALL;
        // SAFETY: The attribute expects a pointer to this sized DWM preference for a live HWND.
        let result = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                ptr::from_ref(&preference).cast(),
                size_of_val(&preference) as u32,
            )
        };
        match result {
            Ok(()) => return true,
            Err(error) => eprintln!("Pinlet will use a composition corner clip: {error}"),
        }
    }
    false
}

pub(crate) fn show(hwnd: HWND, visible: bool) {
    // SAFETY: This shows or hides our own popup without activating it.
    let _ = unsafe { ShowWindow(hwnd, if visible { SW_SHOWNA } else { SW_HIDE }) };
}

pub(crate) fn enable_click_through(hwnd: HWND) -> Result<ClickThroughBackend> {
    match set_layered(hwnd, true) {
        Ok(()) => Ok(ClickThroughBackend::Layered),
        Err(error) => {
            eprintln!("Pinlet will use an empty window region for click-through: {error}");
            set_layered(hwnd, false)?;
            OwnedRegion::empty()?.assign(hwnd)?;
            Ok(ClickThroughBackend::EmptyRegion)
        }
    }
}

pub(crate) fn disable_click_through(hwnd: HWND, backend: ClickThroughBackend) -> Result<()> {
    match backend {
        ClickThroughBackend::Layered => {
            let result = set_layered(hwnd, false);
            if result.is_err() {
                if let Err(error) = set_layered(hwnd, true) {
                    eprintln!(
                        "Pinlet could not restore layered click-through after an error: {error}"
                    );
                }
            }
            result
        }
        ClickThroughBackend::EmptyRegion => {
            // SAFETY: Passing a null region removes the system-owned clip from our live window.
            if unsafe { SetWindowRgn(hwnd, None, true) } == 0 {
                return Err(Error::new(
                    E_FAIL,
                    "Could not restore the widget window region",
                ));
            }
            Ok(())
        }
    }
}

fn set_layered(hwnd: HWND, enabled: bool) -> Result<()> {
    let flags = (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as isize;
    // SAFETY: GWL_EXSTYLE accesses our own live window's extended style. A zero
    // previous value is valid when the last error slot still contains ERROR_SUCCESS.
    unsafe {
        let previous = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = if enabled {
            previous | flags
        } else {
            previous & !flags
        };
        SetLastError(ERROR_SUCCESS);
        if SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next) == 0 && GetLastError() != ERROR_SUCCESS {
            return Err(Error::from_thread());
        }
        if enabled {
            SetLayeredWindowAttributes(hwnd, COLORREF(0), u8::MAX, LWA_ALPHA)?;
        }
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        )?;
    }
    capture_affinity::apply(hwnd)
}

fn invalid_frame() -> Error {
    Error::new(
        E_INVALIDARG,
        "Widget frame is outside Win32's physical-pixel range",
    )
}

fn window_error(error: Error) -> OverlayError {
    OverlayError::Window(error.to_string())
}

fn gpu_error(error: Error) -> OverlayError {
    OverlayError::Gpu(error.to_string())
}

#[cfg(test)]
mod native_tests;
