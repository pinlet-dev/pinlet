//! Full-screen frozen multi-monitor overlay for static magnification and annotation.

use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc, time::Instant};

use pinlet_core::{
    config::OcrHoldModifier,
    controller::ScreenAnnotateOutcome,
    geometry::{MonitorId, MonitorInfo, PhysPoint, ScreenRect, VirtualDesktop},
    i18n::format_text,
    image::CpuImage,
    screen_annotate::{render_viewport_image, MosaicAnnotation},
};
use pinlet_platform::OverlayError;
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::{Direct2D::ID2D1Bitmap1, Gdi::GdiFlush},
    UI::{
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetFocus},
        WindowsAndMessaging::{
            GetCursorPos, GetWindowRect, SetForegroundWindow, ShowWindow, SW_SHOWNOACTIVATE,
            WNDCLASS_STYLES, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

use crate::{
    gfx::{FrameTexture, GfxDevice, WindowSurface},
    monitors::screen_rect,
    ocr_engine::OcrTask,
    runtime::waker::WindowWaker,
    system::locale,
    win_util::{
        raii::OwnedHwnd,
        wndclass::{WindowClass, WindowOptions},
    },
};

use super::{
    screen_annotate_export::{render_export_d2d, sync_mosaic_textures},
    screen_annotate_menu::{self, AnnotateMenuState},
    screen_annotate_proc::AnnotateProcedure,
    screen_annotate_render::render,
    screen_annotate_state::{AnnotateCursors, DragMode},
    screen_annotate_text::TextEditorPopup,
    QuickToast,
};

pub(super) use super::screen_annotate_state::{AnnotateEnd, AnnotateInputState};

static CLASS: WindowClass =
    WindowClass::new("Pinlet.ScreenAnnotate", WNDCLASS_STYLES(0)).with_capture_affinity();

pub(super) struct ScreenAnnotateSession {
    text_editor: Option<TextEditorPopup>,
    windows: Vec<AnnotateWindow>,
    frozen: Vec<(MonitorInfo, Arc<CpuImage>)>,
    working_images: Option<Vec<CpuImage>>,
    applied_mosaics: Vec<MosaicAnnotation>,
    original_textures: Vec<FrameTexture>,
    textures: Vec<FrameTexture>,
    ocr_task: Option<OcrTask>,
    cursors: AnnotateCursors,
    _gfx: Arc<GfxDevice>,
    input: Rc<RefCell<AnnotateInputState>>,
}

impl ScreenAnnotateSession {
    pub(super) fn open(
        desktop: VirtualDesktop,
        frozen_frames: Vec<(MonitorId, CpuImage)>,
        ocr_hold_modifier: OcrHoldModifier,
        waker: Option<Arc<WindowWaker>>,
    ) -> Result<Self, OverlayError> {
        if desktop.monitors.is_empty() || frozen_frames.len() != desktop.monitors.len() {
            return Err(window_error(
                "Monitor layout changed during desktop capture",
            ));
        }
        let desktop_bounds = desktop.bounds();
        if desktop_bounds.is_empty() {
            return Err(window_error("Virtual desktop bounds are empty"));
        }
        let mut frame_map: HashMap<_, _> = frozen_frames.into_iter().collect();
        let gfx = GfxDevice::acquire().map_err(gpu_error)?;

        let mut frozen = Vec::with_capacity(desktop.monitors.len());
        let mut original_textures = Vec::with_capacity(desktop.monitors.len());
        let mut textures = Vec::with_capacity(desktop.monitors.len());
        for monitor in &desktop.monitors {
            let image = frame_map
                .remove(&monitor.id)
                .filter(|img| img.size == monitor.bounds.size())
                .ok_or_else(|| window_error("Frozen frame no longer matches its monitor"))?;
            let orig_tex = FrameTexture::from_image(Arc::clone(&gfx), &image).map_err(gpu_error)?;
            let texture = FrameTexture::from_image(Arc::clone(&gfx), &image).map_err(gpu_error)?;
            frozen.push((monitor.clone(), Arc::new(image)));
            original_textures.push(orig_tex);
            textures.push(texture);
        }

        let mut point = POINT::default();
        // SAFETY: Output POINT is writable on this Per-Monitor V2 UI thread.
        let cursor = unsafe { GetCursorPos(&mut point) }
            .ok()
            .map(|()| PhysPoint {
                x: point.x,
                y: point.y,
            });
        let focus = cursor
            .and_then(|pt| desktop.monitor_at(pt).map(|m| m.id))
            .or_else(|| desktop.primary().map(|m| m.id));

        let cursors = AnnotateCursors::load()?;
        let frozen_samples: Vec<(ScreenRect, Arc<CpuImage>)> = frozen
            .iter()
            .map(|(m, img)| (m.bounds, Arc::clone(img)))
            .collect();
        let ocr_task = Some(OcrTask::spawn(
            desktop_bounds,
            frozen_samples.clone(),
            waker,
        ));
        let input = Rc::new(RefCell::new(AnnotateInputState::new(
            desktop_bounds,
            cursor,
            frozen_samples,
            ocr_hold_modifier,
        )));

        let texture_refs: Vec<(ScreenRect, &FrameTexture, &FrameTexture)> = frozen
            .iter()
            .zip(textures.iter().zip(original_textures.iter()))
            .map(|((monitor, _), (tex, orig))| (monitor.bounds, tex, orig))
            .collect();

        let mut windows = Vec::with_capacity(frozen.len());
        for (monitor, _) in &frozen {
            windows.push(AnnotateWindow::new(
                monitor.clone(),
                &texture_refs,
                &gfx,
                &input,
                cursors,
            )?);
        }

        let mut session = Self {
            text_editor: None,
            windows,
            frozen,
            working_images: None,
            applied_mosaics: Vec::new(),
            original_textures,
            textures,
            ocr_task,
            cursors,
            _gfx: gfx,
            input,
        };
        session.draw()?;
        session.show(focus)?;
        Ok(session)
    }

    fn show(&self, focus: Option<MonitorId>) -> Result<(), OverlayError> {
        self.input.borrow_mut().shown = true;
        for window in &self.windows {
            let hwnd = window.hwnd()?;
            // SAFETY: Each popup is live on this thread and already has a rendered frame.
            let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        }
        if let Some(window) = self
            .windows
            .iter()
            .find(|w| Some(w.monitor.id) == focus)
            .or_else(|| self.windows.first())
        {
            let hwnd = window.hwnd()?;
            // SAFETY: Live overlay window; Windows decides whether foreground focus is allowed.
            let _ = unsafe { SetForegroundWindow(hwnd) };
        }
        Ok(())
    }

    pub(super) fn request_cancel(&self) {
        let mut input = self.input.borrow_mut();
        if input.text_editor_active {
            input.pending_text_commit = true;
            input.dirty = true;
        } else {
            input.end = Some(AnnotateEnd::Cancelled);
        }
    }

    fn close_text_editor(
        &mut self,
        commit: bool,
        toggle_escape: &mut dyn FnMut(bool),
        restore_focus: bool,
    ) {
        let Some(editor) = self.text_editor.take() else {
            let mut input = self.input.borrow_mut();
            input.text_editor_active = false;
            input.live_text_editor = None;
            input.pending_text_commit = false;
            input.pending_text_cancel = false;
            return;
        };
        let owner = editor.owner_hwnd();
        {
            let mut input = self.input.borrow_mut();
            if commit {
                editor.commit_into(&mut input.state);
            }
            input.text_editor_active = false;
            input.live_text_editor = None;
            input.pending_text_commit = false;
            input.pending_text_cancel = false;
            input.refresh_hover();
            input.dirty = true;
        }
        drop(editor);
        toggle_escape(true);
        if restore_focus && !owner.0.is_null() {
            // SAFETY: Restores keyboard focus to the live overlay window after closing text input.
            unsafe {
                let _ = SetForegroundWindow(owner);
                let _ = SetFocus(Some(owner));
            }
        }
    }

    pub(super) fn next_deadline(&self) -> Option<Instant> {
        self.input.borrow().ocr.toast_deadline()
    }

    pub(super) fn poll(&mut self, toggle_escape: &mut dyn FnMut(bool)) -> Option<AnnotateEnd> {
        self.input
            .borrow_mut()
            .poll_ocr_and_toast(&mut self.ocr_task);
        let (should_cancel, should_commit, pending_open, has_menu) = {
            let mut input = self.input.borrow_mut();
            let cancel = std::mem::take(&mut input.pending_text_cancel);
            let commit = std::mem::take(&mut input.pending_text_commit);
            let open = input.pending_text_open.take();
            (cancel, commit, open, input.pending_menu.is_some())
        };
        if should_cancel {
            self.close_text_editor(false, toggle_escape, !has_menu && pending_open.is_none());
        } else if should_commit {
            self.close_text_editor(true, toggle_escape, !has_menu && pending_open.is_none());
        }
        if let Some(req) = pending_open {
            if self.text_editor.is_some() {
                self.close_text_editor(true, toggle_escape, false);
            }
            let (vp, color, font_size) = {
                let input = self.input.borrow();
                (
                    *input.state.viewport(),
                    input.state.color(),
                    input.state.text_font_size(),
                )
            };
            match TextEditorPopup::open(
                req.owner,
                req.monitor_bounds,
                vp,
                color,
                font_size,
                req.box_img,
                self.cursors.sizeall,
                Rc::clone(&self.input),
            ) {
                Ok(editor) => {
                    self.text_editor = Some(editor);
                    self.input.borrow_mut().text_editor_active = true;
                    toggle_escape(false);
                }
                Err(error) => {
                    eprintln!("Pinlet could not open text annotation editor: {error}");
                }
            }
        }

        let pending_menu = self.input.borrow_mut().pending_menu.take();
        if let Some((monitor, hwnd, anchor)) = pending_menu {
            if self.text_editor.is_some() {
                self.close_text_editor(true, toggle_escape, false);
            }
            if std::mem::take(&mut self.input.borrow_mut().dirty) {
                if let Err(error) = self.draw() {
                    return Some(AnnotateEnd::Failed(error.to_string()));
                }
            }
            let menu_state = {
                let input = self.input.borrow();
                AnnotateMenuState {
                    tool: input.state.tool(),
                    color: input.state.color(),
                    width: input.state.width(),
                    can_undo: input.state.can_undo(),
                    has_items: input.state.has_items(),
                }
            };
            toggle_escape(false);
            let chosen = screen_annotate_menu::choose(hwnd, anchor, &menu_state);
            toggle_escape(true);
            match chosen {
                Ok(Some(action)) => {
                    if let Some(end) = self.input.borrow_mut().apply_menu_action(monitor, action) {
                        return Some(end);
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    eprintln!("Pinlet could not open annotate menu: {error}");
                }
            }
        }

        let redraw = {
            let mut input = self.input.borrow_mut();
            if let Some(end) = input.end.take() {
                drop(input);
                if self.text_editor.is_some() {
                    self.close_text_editor(true, toggle_escape, false);
                }
                return Some(end);
            }
            std::mem::take(&mut input.dirty)
        };
        if redraw {
            if let Err(error) = self.draw() {
                return Some(AnnotateEnd::Failed(error.to_string()));
            }
        }
        None
    }

    fn sync_mosaic_textures(&mut self) -> Result<(), OverlayError> {
        let (desktop, committed) = {
            let input = self.input.borrow();
            (
                input.state.viewport().desktop_bounds(),
                input.state.epoch0_committed_mosaics(),
            )
        };
        sync_mosaic_textures(
            desktop,
            committed,
            &mut self.applied_mosaics,
            &self.frozen,
            &mut self.working_images,
            &self.textures,
        )
    }

    fn draw(&mut self) -> Result<(), OverlayError> {
        self.sync_mosaic_textures()?;
        let original_sources: Vec<(ScreenRect, &CpuImage)> = self
            .frozen
            .iter()
            .map(|(m, img)| (m.bounds, img.as_ref()))
            .collect();
        let mosaic_sources: Vec<(ScreenRect, &CpuImage)> = match &self.working_images {
            Some(working) => self
                .frozen
                .iter()
                .zip(working.iter())
                .map(|((m, _), img)| (m.bounds, img))
                .collect(),
            None => original_sources.clone(),
        };
        let state = self.input.borrow();
        let overlay = super::screen_annotate_render::SceneOverlay {
            hovered_item: (!state.space_down).then_some(state.hovered_item).flatten(),
            live_text: state.live_text_editor.as_ref(),
            cursor_phys: (!state.space_down)
                .then_some(state.last_cursor_phys)
                .flatten(),
            ocr_highlights: &state.ocr.highlight_rects,
            ocr_toast: state.ocr.toast_text(),
            show_color_picker: state.state.is_color_picker_active()
                && !state.space_down
                && !state.ocr_active()
                && !state.text_editor_active
                && matches!(state.drag, DragMode::None),
        };
        for window in &mut self.windows {
            render(
                &mut window.surface,
                &window.monitor,
                &window.bitmaps,
                &window.original_bitmaps,
                &mosaic_sources,
                &original_sources,
                &state.state,
                overlay,
            )
            .map_err(gpu_error)?;
        }
        Ok(())
    }

    pub(super) fn finish(
        mut self,
        end: AnnotateEnd,
    ) -> (ScreenAnnotateOutcome, Option<QuickToast>) {
        let mut toast = None;
        let outcome = match end {
            AnnotateEnd::Cancelled => ScreenAnnotateOutcome::Cancelled,
            AnnotateEnd::ColorPicked { hex, rgb } => {
                toast = Some(QuickToast {
                    message: format_text(locale::strings().color_copied_toast, hex),
                    swatch: Some(rgb),
                });
                ScreenAnnotateOutcome::Cancelled
            }
            AnnotateEnd::Failed(reason) => ScreenAnnotateOutcome::Failed(reason),
            AnnotateEnd::Copy { monitor } => match self.render_export(monitor) {
                Ok(image) => ScreenAnnotateOutcome::Copy(Box::new(image)),
                Err(error) => ScreenAnnotateOutcome::Failed(error.to_string()),
            },
            AnnotateEnd::Save { monitor } => match self.render_export(monitor) {
                Ok(image) => ScreenAnnotateOutcome::Save(Box::new(image)),
                Err(error) => ScreenAnnotateOutcome::Failed(error.to_string()),
            },
            AnnotateEnd::Pin { monitor } => match self.render_export(monitor) {
                Ok(image) => ScreenAnnotateOutcome::Pin {
                    monitor,
                    image: Box::new(image),
                },
                Err(error) => ScreenAnnotateOutcome::Failed(error.to_string()),
            },
        };
        drop(self);
        (outcome, toast)
    }

    fn render_export(&mut self, monitor_id: MonitorId) -> Result<CpuImage, OverlayError> {
        // SAFETY: Synchronizes any queued GDI operations on this UI thread before reading pixels.
        let _ = unsafe { GdiFlush() };
        self.sync_mosaic_textures()?;
        let target = self
            .frozen
            .iter()
            .find(|(m, _)| m.id == monitor_id)
            .or_else(|| self.frozen.first())
            .ok_or_else(|| window_error("Annotate monitor is unavailable"))?
            .0
            .bounds;
        let state = &self.input.borrow().state;
        if state.has_text_notes() {
            return render_export_d2d(
                &self._gfx,
                target,
                &self.frozen,
                &self.textures,
                &self.original_textures,
                state,
            )
            .map_err(gpu_error);
        }
        let sources: Vec<(ScreenRect, &CpuImage)> = self
            .frozen
            .iter()
            .map(|(m, img)| (m.bounds, img.as_ref()))
            .collect();
        Ok(render_viewport_image(state, &sources, target))
    }
}

impl Drop for ScreenAnnotateSession {
    fn drop(&mut self) {
        // SAFETY: Queries mouse capture on the current UI thread.
        let captured = unsafe { GetCapture() };
        if self
            .windows
            .iter()
            .any(|w| w.window.as_raw() == Some(captured))
        {
            // SAFETY: The captured window belongs to this session on this UI thread.
            let _ = unsafe { ReleaseCapture() };
        }
    }
}

struct AnnotateWindow {
    // Release D2D bitmaps and swap chain before closing the native window.
    bitmaps: Vec<(ScreenRect, ID2D1Bitmap1)>,
    original_bitmaps: Vec<(ScreenRect, ID2D1Bitmap1)>,
    surface: WindowSurface,
    window: Rc<OwnedHwnd>,
    monitor: MonitorInfo,
}

impl AnnotateWindow {
    fn new(
        monitor: MonitorInfo,
        textures: &[(ScreenRect, &FrameTexture, &FrameTexture)],
        gfx: &Arc<GfxDevice>,
        input: &Rc<RefCell<AnnotateInputState>>,
        cursors: AnnotateCursors,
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
                    AnnotateProcedure {
                        monitor: monitor.clone(),
                        input: Rc::clone(input),
                        cursors,
                    },
                )
                .map_err(window_error)?,
        );
        let hwnd = window
            .as_raw()
            .ok_or_else(|| window_error("Screen annotate window closed"))?;
        let mut bounds = RECT::default();
        // SAFETY: The popup is live and the output RECT is writable on this PMv2 thread.
        unsafe { GetWindowRect(hwnd, &mut bounds) }.map_err(window_error)?;
        if screen_rect(bounds) != Some(monitor.bounds) {
            return Err(window_error(
                "Screen annotate window bounds differ from its monitor",
            ));
        }
        let surface =
            WindowSurface::new(Rc::clone(&window), Arc::clone(gfx), monitor.bounds.size())
                .map_err(gpu_error)?;
        let mut bitmaps = Vec::with_capacity(textures.len());
        let mut original_bitmaps = Vec::with_capacity(textures.len());
        for &(rect, texture, orig_texture) in textures {
            bitmaps.push((rect, surface.desktop_bitmap(texture).map_err(gpu_error)?));
            original_bitmaps.push((
                rect,
                surface.desktop_bitmap(orig_texture).map_err(gpu_error)?,
            ));
        }
        Ok(Self {
            bitmaps,
            original_bitmaps,
            surface,
            window,
            monitor,
        })
    }

    fn hwnd(&self) -> Result<HWND, OverlayError> {
        self.window
            .as_raw()
            .ok_or_else(|| window_error("Screen annotate window closed"))
    }
}

fn window_error(error: impl std::fmt::Display) -> OverlayError {
    OverlayError::Window(error.to_string())
}

fn gpu_error(error: windows::core::Error) -> OverlayError {
    OverlayError::Gpu(error.to_string())
}
