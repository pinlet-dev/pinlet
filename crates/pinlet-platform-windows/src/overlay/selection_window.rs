mod proc;

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use pinlet_core::{
    controller::{SelectionOutcome, SelectionPurpose, SelectionRequest, WindowHint},
    geometry::{MonitorId, MonitorInfo, PhysPoint, ScreenRect},
    hotkey::Modifiers,
    image::CpuImage,
    ocr::{extract_ocr_text_in_rect, format_ocr_lines},
};
use pinlet_platform::OverlayError;
use pinlet_ui::Color;
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Direct2D::ID2D1Bitmap1,
    UI::{
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture},
        WindowsAndMessaging::{
            GetCursorPos, GetWindowRect, LoadCursorW, SetForegroundWindow, ShowWindow, HCURSOR,
            IDC_ARROW, IDC_CROSS, IDC_IBEAM, SW_SHOWNOACTIVATE, WNDCLASS_STYLES,
            WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

use crate::{
    clipboard::copy_text_to_clipboard,
    gfx::{FrameTexture, GfxDevice, WindowSurface},
    monitors::screen_rect,
    ocr_engine::{recognize_image_sync, OcrTask},
    runtime::waker::WindowWaker,
    system::locale,
    win_util::{
        raii::OwnedHwnd,
        wndclass::{WindowClass, WindowOptions},
    },
};

use super::{
    ocr_state::OcrOverlayState,
    selection_render::{render, SelectionView},
    selection_toolbar::OverlayMode,
    QuickToast, SelectionCrop,
};
use proc::SelectionProcedure;

const FOCUS_GRACE: Duration = Duration::from_millis(300);
static CLASS: WindowClass =
    WindowClass::new("Pinlet.Selection", WNDCLASS_STYLES(0)).with_capture_affinity();

pub(super) enum SelectionEnd {
    Completed {
        monitor: MonitorId,
        rect: ScreenRect,
        modifiers: Modifiers,
        mode: OverlayMode,
    },
    RecordFullScreen {
        monitor: MonitorId,
    },
    ScrollCapture {
        monitor: MonitorId,
        rect: ScreenRect,
    },
    OcrRegion {
        monitor: MonitorId,
        rect: ScreenRect,
    },
    Cancelled,
    Failed(String),
}

#[derive(Default)]
struct InputState {
    view: SelectionView,
    desktop_bounds: ScreenRect,
    alt_down: bool,
    arrow: HCURSOR,
    ibeam: HCURSOR,
    ocr: OcrOverlayState,
    dirty: bool,
    end: Option<SelectionEnd>,
    shown_at: Option<Instant>,
    windows: Vec<HWND>,
}

pub(super) struct SelectionSession {
    windows: Vec<SelectionWindow>,
    frozen_cpu: Vec<(MonitorId, ScreenRect, Arc<CpuImage>)>,
    ocr_task: Option<OcrTask>,
    ocr_completed: bool,
    gfx: Arc<GfxDevice>,
    input: Rc<RefCell<InputState>>,
    catalog: Vec<WindowHint>,
    accent: Color,
}

impl SelectionSession {
    #[cfg(test)]
    pub(super) fn open(request: SelectionRequest) -> Result<Self, OverlayError> {
        Self::open_with_waker(request, None)
    }

    pub(super) fn open_with_waker(
        request: SelectionRequest,
        waker: Option<Arc<WindowWaker>>,
    ) -> Result<Self, OverlayError> {
        let SelectionRequest {
            desktop,
            frozen,
            windows: catalog,
            accent,
            min_selection_px,
            purpose,
        } = request;
        let initial_mode = match purpose {
            SelectionPurpose::Capture => OverlayMode::Capture,
            SelectionPurpose::RealtimeWeb(_)
            | SelectionPurpose::WindowMonitor(_)
            | SelectionPurpose::RealtimeScreen => OverlayMode::Realtime,
            SelectionPurpose::RecordRegion => OverlayMode::RecordRegion,
        };
        if desktop.monitors.is_empty()
            || (!initial_mode.is_transparent() && frozen.len() != desktop.monitors.len())
        {
            return Err(window_error(
                "Monitor layout changed during desktop capture",
            ));
        }
        let mut frozen: HashMap<_, _> = frozen.into_iter().collect();
        let gfx = GfxDevice::acquire().map_err(gpu_error)?;
        let mut point = POINT::default();
        // SAFETY: The cursor output is writable and this is the DPI-aware UI thread.
        let cursor = unsafe { GetCursorPos(&mut point) }
            .ok()
            .map(|()| PhysPoint {
                x: point.x,
                y: point.y,
            });
        let pointer = cursor.and_then(|cursor| {
            desktop
                .monitor_at(cursor)
                .map(|monitor| (monitor.id, cursor))
        });
        let focus = pointer
            .map(|(id, _)| id)
            .or_else(|| desktop.primary().map(|monitor| monitor.id));
        // SAFETY: IDC_ARROW, IDC_CROSS, and IDC_IBEAM identify system-owned cursors.
        let arrow = unsafe { LoadCursorW(None, IDC_ARROW) }.map_err(window_error)?;
        // SAFETY: IDC_CROSS identifies a system-owned cursor with process-long lifetime.
        let crosshair = unsafe { LoadCursorW(None, IDC_CROSS) }.map_err(window_error)?;
        // SAFETY: IDC_IBEAM identifies a system-owned cursor with process-long lifetime.
        let ibeam = unsafe { LoadCursorW(None, IDC_IBEAM) }.map_err(window_error)?;
        let desktop_bounds = desktop.bounds();
        let input = Rc::new(RefCell::new(InputState {
            view: SelectionView {
                pointer,
                mode: initial_mode,
                ..SelectionView::default()
            },
            desktop_bounds,
            arrow,
            ibeam,
            ..InputState::default()
        }));
        let mut windows = Vec::with_capacity(desktop.monitors.len());
        let mut frozen_cpu = Vec::new();
        let mut ocr_frames = Vec::new();
        for monitor in desktop.monitors {
            let image = frozen
                .remove(&monitor.id)
                .filter(|image| image.size == monitor.bounds.size())
                .map(Arc::new);
            if !initial_mode.is_transparent() && image.is_none() {
                return Err(window_error("Frozen frame no longer matches its monitor"));
            }
            if let Some(img) = &image {
                if initial_mode == OverlayMode::Capture {
                    frozen_cpu.push((monitor.id, monitor.bounds, Arc::clone(img)));
                    ocr_frames.push((monitor.bounds, Arc::clone(img)));
                }
            }
            windows.push(SelectionWindow::new(
                monitor,
                image.as_deref(),
                &gfx,
                &input,
                min_selection_px,
                crosshair,
            )?);
        }
        let ocr_task =
            (!ocr_frames.is_empty()).then(|| OcrTask::spawn(desktop_bounds, ocr_frames, waker));
        let [r, g, b] = accent;
        let mut session = Self {
            windows,
            frozen_cpu,
            ocr_task,
            ocr_completed: false,
            gfx,
            input,
            catalog,
            accent: Color::from_rgb8(r, g, b),
        };
        let view = session.input.borrow().view;
        session.draw(view)?;
        session.show(focus)?;
        Ok(session)
    }

    fn show(&self, focus: Option<MonitorId>) -> Result<(), OverlayError> {
        let windows = self
            .windows
            .iter()
            .map(SelectionWindow::hwnd)
            .collect::<Result<Vec<_>, _>>()?;
        {
            let mut input = self.input.borrow_mut();
            input.windows.clone_from(&windows);
            input.shown_at = Some(Instant::now());
        }
        for window in &windows {
            // SAFETY: Each popup is live on this thread and already has a rendered frame.
            let _ = unsafe { ShowWindow(*window, SW_SHOWNOACTIVATE) };
        }
        if let Some(window) = self
            .windows
            .iter()
            .find(|window| Some(window.monitor.id) == focus)
            .or_else(|| self.windows.first())
        {
            let hwnd = window.hwnd()?;
            // SAFETY: This is a live selection window. Windows decides whether activation is permitted.
            let _ = unsafe { SetForegroundWindow(hwnd) };
        }
        Ok(())
    }

    pub(super) fn request_cancel(&self) {
        self.input.borrow_mut().end = Some(SelectionEnd::Cancelled);
    }

    pub(super) fn next_deadline(&self) -> Option<Instant> {
        self.input.borrow().ocr.toast_deadline()
    }

    pub(super) fn poll(&mut self) -> Option<SelectionEnd> {
        if let Some(lines) = self.ocr_task.as_ref().and_then(OcrTask::try_take) {
            self.ocr_task = None;
            self.ocr_completed = true;
            let mut input = self.input.borrow_mut();
            input.ocr.set_lines(lines);
            if let Some((mon_id, pt)) = input.view.pointer {
                let active = input.view.mode == OverlayMode::Capture
                    && input.view.drag.is_none()
                    && (input.alt_down
                        || input
                            .view
                            .locked
                            .is_some_and(|(id, r)| id == mon_id && r.contains_point(pt)));
                if active {
                    let ix = (pt.x - input.desktop_bounds.x) as f32;
                    let iy = (pt.y - input.desktop_bounds.y) as f32;
                    if input.ocr.update_hover(ix, iy) {
                        input.dirty = true;
                    }
                }
            }
        }
        let view = {
            let mut input = self.input.borrow_mut();
            if input.ocr.tick_toast(Instant::now()) {
                input.dirty = true;
            }
            if let Some(end) = input.end.take() {
                return Some(end);
            }
            std::mem::take(&mut input.dirty).then_some(input.view)
        }?;
        self.draw(view)
            .err()
            .map(|error| SelectionEnd::Failed(error.to_string()))
    }

    fn draw(&mut self, view: SelectionView) -> Result<(), OverlayError> {
        let input = self.input.borrow();
        for window in &mut self.windows {
            render(
                &mut window.surface,
                window.bitmap.as_ref(),
                &window.monitor,
                input.desktop_bounds,
                self.accent,
                view,
                &input.ocr,
            )
            .map_err(gpu_error)?;
        }
        Ok(())
    }

    pub(super) fn finish(
        mut self,
        end: SelectionEnd,
    ) -> (SelectionOutcome, Option<SelectionCrop>, Option<QuickToast>) {
        let completed = match end {
            SelectionEnd::Cancelled => (SelectionOutcome::Cancelled, None, None),
            SelectionEnd::Failed(error) => (SelectionOutcome::Failed(error), None, None),
            SelectionEnd::RecordFullScreen { monitor } => {
                (SelectionOutcome::RecordFullScreen { monitor }, None, None)
            }
            SelectionEnd::ScrollCapture { monitor, rect } => (
                SelectionOutcome::ScrollCapture { monitor, rect },
                None,
                None,
            ),
            SelectionEnd::OcrRegion { monitor, rect } => {
                let toast = self.finish_ocr_region(monitor, rect);
                (SelectionOutcome::Cancelled, None, Some(toast))
            }
            SelectionEnd::Completed {
                monitor,
                rect,
                modifiers,
                mode: OverlayMode::RecordRegion,
            } => {
                let _ = modifiers;
                (SelectionOutcome::RecordRegion { monitor, rect }, None, None)
            }
            SelectionEnd::Completed {
                monitor,
                rect,
                modifiers,
                mode: OverlayMode::Realtime,
            } => {
                let _ = modifiers;
                let window_hint = self
                    .catalog
                    .iter()
                    .find(|entry| entry.frame.contains_rect(&rect))
                    .cloned();
                let crop = self.crop(monitor, rect).ok().map(|image| SelectionCrop {
                    monitor,
                    rect,
                    image: Arc::new(image),
                    _pin_device: Some(Arc::clone(&self.gfx)),
                });
                (
                    SelectionOutcome::RealtimeRegion {
                        monitor,
                        rect,
                        window_hint,
                    },
                    crop,
                    None,
                )
            }
            SelectionEnd::Completed {
                monitor,
                rect,
                modifiers,
                mode: OverlayMode::Capture | OverlayMode::OcrRegion,
            } => match self.crop(monitor, rect) {
                Ok(image) => (
                    SelectionOutcome::StaticPin {
                        monitor,
                        rect,
                        modifiers,
                    },
                    Some(SelectionCrop {
                        monitor,
                        rect,
                        image: Arc::new(image),
                        _pin_device: None,
                    }),
                    None,
                ),
                Err(error) => (SelectionOutcome::Failed(error.to_string()), None, None),
            },
        };
        drop(self);
        completed
    }

    fn finish_ocr_region(&mut self, monitor: MonitorId, rect: ScreenRect) -> QuickToast {
        if let Some(lines) = self.ocr_task.as_ref().and_then(OcrTask::try_take) {
            self.ocr_task = None;
            self.ocr_completed = true;
            self.input.borrow_mut().ocr.set_lines(lines);
        }
        self.ocr_task = None;

        let text = if self.ocr_completed {
            let input = self.input.borrow();
            extract_ocr_text_in_rect(&input.ocr.lines, input.desktop_bounds, rect)
        } else if let Ok(cropped) = self.crop_cpu_or_gpu(monitor, rect) {
            let lines = recognize_image_sync(&cropped);
            format_ocr_lines(&lines)
        } else {
            String::new()
        };

        let s = locale::strings();
        if !text.trim().is_empty() {
            let owner = self
                .windows
                .iter()
                .find(|w| w.monitor.id == monitor)
                .or_else(|| self.windows.first())
                .and_then(|w| w.hwnd().ok());
            if let Some(hwnd) = owner {
                let _ = copy_text_to_clipboard(hwnd, &text);
            }
            QuickToast {
                message: s.ocr_region_copied_toast.to_owned(),
                swatch: None,
            }
        } else {
            QuickToast {
                message: s.ocr_no_text_toast.to_owned(),
                swatch: None,
            }
        }
    }

    fn crop_cpu_or_gpu(
        &self,
        monitor: MonitorId,
        rect: ScreenRect,
    ) -> Result<CpuImage, OverlayError> {
        if let Some((_, bounds, image)) = self.frozen_cpu.iter().find(|(id, _, _)| *id == monitor) {
            if let Some(local) = crop_rect(rect, *bounds) {
                if let Ok(cropped) = image.crop(&local) {
                    return Ok(cropped);
                }
            }
        }
        self.crop(monitor, rect)
    }

    fn crop(&self, monitor: MonitorId, rect: ScreenRect) -> Result<CpuImage, OverlayError> {
        let window = self
            .windows
            .iter()
            .find(|window| window.monitor.id == monitor)
            .ok_or_else(|| window_error("Selection monitor is unavailable"))?;
        let frame = window
            .frame
            .as_ref()
            .ok_or_else(|| window_error("Frozen frame is unavailable"))?;
        let local = crop_rect(rect, window.monitor.bounds)
            .ok_or_else(|| window_error("Selection is outside its frozen monitor"))?;
        frame.readback_region(Some(local)).map_err(gpu_error)
    }
}

impl Drop for SelectionSession {
    fn drop(&mut self) {
        // SAFETY: This queries mouse capture on the current UI thread.
        let captured = unsafe { GetCapture() };
        if self
            .windows
            .iter()
            .any(|window| window.window.as_raw() == Some(captured))
        {
            // SAFETY: The captured window belongs to this session and this UI thread.
            let _ = unsafe { ReleaseCapture() };
        }
    }
}

struct SelectionWindow {
    // Release the frozen bitmap and swap chain before closing the native window.
    bitmap: Option<ID2D1Bitmap1>,
    frame: Option<FrameTexture>,
    surface: WindowSurface,
    window: Rc<OwnedHwnd>,
    monitor: MonitorInfo,
}

impl SelectionWindow {
    fn new(
        monitor: MonitorInfo,
        image: Option<&CpuImage>,
        gfx: &Arc<GfxDevice>,
        input: &Rc<RefCell<InputState>>,
        min_selection_px: u32,
        crosshair: HCURSOR,
    ) -> Result<Self, OverlayError> {
        let window = Rc::new(
            CLASS
                .create(
                    WindowOptions {
                        title: "",
                        frame: monitor.bounds,
                        style: WS_POPUP,
                        extended_style: WS_EX_TOPMOST
                            | WS_EX_TOOLWINDOW
                            | WS_EX_NOREDIRECTIONBITMAP,
                        owner: None,
                    },
                    SelectionProcedure {
                        monitor: monitor.clone(),
                        input: Rc::clone(input),
                        min_selection_px,
                        crosshair,
                    },
                )
                .map_err(window_error)?,
        );
        let hwnd = window
            .as_raw()
            .ok_or_else(|| window_error("Selection window closed"))?;
        let mut bounds = RECT::default();
        // SAFETY: The popup is live and the rectangle is writable on this PMv2 thread.
        unsafe { GetWindowRect(hwnd, &mut bounds) }.map_err(window_error)?;
        if screen_rect(bounds) != Some(monitor.bounds) {
            return Err(window_error(
                "Selection window bounds differ from its monitor",
            ));
        }
        let surface =
            WindowSurface::new(Rc::clone(&window), Arc::clone(gfx), monitor.bounds.size())
                .map_err(gpu_error)?;
        let (bitmap, frame) = match image {
            Some(image) => {
                let frame = FrameTexture::from_image(Arc::clone(gfx), image).map_err(gpu_error)?;
                let bitmap = surface.desktop_bitmap(&frame).map_err(gpu_error)?;
                (Some(bitmap), Some(frame))
            }
            None => (None, None),
        };
        Ok(Self {
            bitmap,
            frame,
            surface,
            window,
            monitor,
        })
    }

    fn hwnd(&self) -> Result<HWND, OverlayError> {
        self.window
            .as_raw()
            .ok_or_else(|| window_error("Selection window closed"))
    }
}

fn crop_rect(rect: ScreenRect, monitor: ScreenRect) -> Option<ScreenRect> {
    (!rect.is_empty() && monitor.contains_rect(&rect)).then(|| rect.to_local(monitor.origin()))
}

fn window_error(error: impl std::fmt::Display) -> OverlayError {
    OverlayError::Window(error.to_string())
}

fn gpu_error(error: windows::core::Error) -> OverlayError {
    OverlayError::Gpu(error.to_string())
}

#[cfg(test)]
mod native_tests;
