//! Native selection windows and the UI-thread overlay service.

pub(crate) mod annotate;
mod color_picker_render;
pub(crate) mod context_menu;
mod ocr_state;
mod screen_annotate_export;
mod screen_annotate_menu;
mod screen_annotate_proc;
mod screen_annotate_render;
mod screen_annotate_render_overlay;
mod screen_annotate_state;
mod screen_annotate_text;
mod screen_annotate_text_edit;
mod screen_annotate_window;
mod scroll_capture;
mod selection_render;
mod selection_toolbar;
mod selection_window;
pub(crate) mod widget_proc;
mod widget_render;
pub(crate) mod widget_window;

pub use widget_window::WidgetWindow;

use std::{cell::RefCell, collections::BTreeMap, rc::Rc, sync::Arc, time::Instant};

use pinlet_core::{
    config::OcrHoldModifier,
    controller::{
        AppEvent, ScreenAnnotateOutcome, ScrollCaptureOutcome, SelectionOutcome, WidgetEvent,
    },
    geometry::{MonitorId, MonitorInfo, ScreenRect, VirtualDesktop},
    hotkey::HotkeySpec,
    image::CpuImage,
    widget::WidgetId,
};
use pinlet_platform::{
    overlay::WidgetWindowSpec, EventSink, OverlayError, SelectionRequest, StreamId, WidgetPatch,
    WindowOverlayEngine,
};

use crate::{
    gfx::{FrameTexture, GfxDevice},
    runtime::waker::WindowWaker,
};
use screen_annotate_window::ScreenAnnotateSession;
use scroll_capture::ScrollCaptureSession;
use selection_window::SelectionSession;

/// Post-exit quick toast payload produced when a frozen overlay exits (e.g. color pick or OCR copy).
pub(crate) struct QuickToast {
    pub message: String,
    pub swatch: Option<[u8; 3]>,
}

/// Pixels cropped from the frozen desktop before the overlay was destroyed.
pub struct SelectionCrop {
    pub monitor: MonitorId,
    pub rect: ScreenRect,
    pub image: Arc<CpuImage>,
    _pin_device: Option<Arc<GfxDevice>>,
}

#[derive(Clone)]
pub struct WindowsOverlay {
    selection: Rc<RefCell<Option<SelectionSession>>>,
    screen_annotate: Rc<RefCell<Option<ScreenAnnotateSession>>>,
    scroll_capture: Rc<RefCell<Option<ScrollCaptureSession>>>,
    widgets: Rc<RefCell<BTreeMap<WidgetId, WidgetWindow>>>,
    pending_toast: Rc<RefCell<Option<QuickToast>>>,
    waker: Option<Arc<WindowWaker>>,
    sink: Arc<dyn EventSink>,
}

impl WindowsOverlay {
    #[cfg(test)]
    pub(crate) fn new(sink: Arc<dyn EventSink>) -> Self {
        Self {
            selection: Rc::default(),
            screen_annotate: Rc::default(),
            scroll_capture: Rc::default(),
            widgets: Rc::default(),
            pending_toast: Rc::default(),
            waker: None,
            sink,
        }
    }

    pub(crate) fn with_waker(sink: Arc<dyn EventSink>, waker: Arc<WindowWaker>) -> Self {
        Self {
            selection: Rc::default(),
            screen_annotate: Rc::default(),
            scroll_capture: Rc::default(),
            widgets: Rc::default(),
            pending_toast: Rc::default(),
            waker: Some(waker),
            sink,
        }
    }

    pub(crate) fn take_quick_toast(&self) -> Option<QuickToast> {
        self.pending_toast.borrow_mut().take()
    }

    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        let sel = self
            .selection
            .borrow()
            .as_ref()
            .and_then(SelectionSession::next_deadline);
        let ann = self
            .screen_annotate
            .borrow()
            .as_ref()
            .and_then(ScreenAnnotateSession::next_deadline);
        sel.into_iter().chain(ann).min()
    }

    pub fn begin_screen_annotate(
        &self,
        desktop: VirtualDesktop,
        frozen: Vec<(MonitorId, CpuImage)>,
        ocr_hold_modifier: OcrHoldModifier,
    ) -> Result<(), OverlayError> {
        if self.selection.borrow().is_some()
            || self.screen_annotate.borrow().is_some()
            || self.scroll_capture.borrow().is_some()
        {
            return Err(OverlayError::Busy);
        }
        let session =
            ScreenAnnotateSession::open(desktop, frozen, ocr_hold_modifier, self.waker.clone())?;
        self.screen_annotate.replace(Some(session));
        Ok(())
    }

    pub fn cancel_screen_annotate(&self) {
        self.discard_screen_annotate();
    }

    pub(crate) fn poll_screen_annotate(
        &self,
        toggle_escape: &mut dyn FnMut(bool),
    ) -> Option<ScreenAnnotateOutcome> {
        let mut current = self.screen_annotate.borrow_mut();
        let end = current.as_mut()?.poll(toggle_escape)?;
        let session = current.take()?;
        drop(current);
        let (outcome, toast) = session.finish(end);
        if let Some(toast) = toast {
            self.pending_toast.replace(Some(toast));
        }
        Some(outcome)
    }

    pub(crate) fn discard_screen_annotate(&self) -> bool {
        self.screen_annotate.borrow_mut().take().is_some()
    }

    pub fn begin_scroll_capture(
        &self,
        monitor: MonitorInfo,
        rect: ScreenRect,
        accent: [u8; 3],
    ) -> Result<(), OverlayError> {
        if self.selection.borrow().is_some()
            || self.screen_annotate.borrow().is_some()
            || self.scroll_capture.borrow().is_some()
        {
            return Err(OverlayError::Busy);
        }
        let session = ScrollCaptureSession::open(monitor, rect, accent, self.waker.clone())?;
        self.scroll_capture.replace(Some(session));
        Ok(())
    }

    pub fn cancel_scroll_capture(&self) {
        self.discard_scroll_capture();
    }

    pub(crate) fn poll_scroll_capture(&self) -> Option<ScrollCaptureOutcome> {
        let mut current = self.scroll_capture.borrow_mut();
        let action = current.as_mut()?.poll()?;
        let session = current.take()?;
        drop(current);
        Some(session.finish(action))
    }

    pub(crate) fn discard_scroll_capture(&self) -> bool {
        self.scroll_capture.borrow_mut().take().is_some()
    }

    pub(crate) fn poll_selection(&self) -> Option<(SelectionOutcome, Option<SelectionCrop>)> {
        let mut current = self.selection.borrow_mut();
        let end = current.as_mut()?.poll()?;
        let session = current.take()?;
        drop(current);
        let (outcome, crop, toast) = session.finish(end);
        if let Some(toast) = toast {
            self.pending_toast.replace(Some(toast));
        }
        Some((outcome, crop))
    }

    pub(crate) fn request_cancel(&self) {
        if let Some(session) = self.selection.borrow().as_ref() {
            session.request_cancel();
        }
        if let Some(session) = self.screen_annotate.borrow().as_ref() {
            session.request_cancel();
        }
        if let Some(session) = self.scroll_capture.borrow().as_ref() {
            session.request_cancel();
        }
    }

    pub(crate) fn discard_selection(&self) -> bool {
        let session = self.selection.borrow_mut().take();
        session.is_some()
    }

    /// Selects Live mode in the native menu even before the first frame arrives.
    pub fn set_live(&self, id: WidgetId) {
        if let Some(widget) = self.widgets.borrow().get(&id) {
            widget.set_live();
        }
    }

    /// Restores cached pixels only while the new graphics surface has no frame.
    pub fn restore_cached_frame(&self, id: WidgetId, image: &CpuImage) -> Result<(), OverlayError> {
        if let Some(widget) = self.widgets.borrow().get(&id) {
            widget
                .restore_cached_frame(image)
                .map_err(|error| OverlayError::Gpu(error.to_string()))?;
        }
        Ok(())
    }

    pub fn refresh_language(&self) {
        for (id, widget) in self.widgets.borrow().iter() {
            if let Err(error) = widget.refresh_language() {
                eprintln!("Pinlet could not redraw widget {id}: {error}");
            }
        }
    }

    /// Toggles freehand annotation mode if the cursor or focus is over a pinned static widget.
    pub fn toggle_annotate_at_cursor(&self) -> bool {
        use windows::Win32::{
            Foundation::POINT,
            UI::WindowsAndMessaging::{
                GetAncestor, GetCursorPos, GetForegroundWindow, WindowFromPoint, GA_ROOT,
            },
        };
        let mut pt = POINT::default();
        // SAFETY: Read-only Win32 cursor and foreground queries on the UI thread.
        let (under, fg) = unsafe {
            let under = GetCursorPos(&mut pt)
                .ok()
                .map(|()| GetAncestor(WindowFromPoint(pt), GA_ROOT));
            (under, GetForegroundWindow())
        };
        for widget in self.widgets.borrow().values() {
            if let Some(hwnd) = widget.raw_hwnd() {
                if under == Some(hwnd) || fg == hwnd {
                    return widget.toggle_annotate();
                }
            }
        }
        false
    }

    pub(crate) fn present_live_frame(&self, id: StreamId, texture: Arc<FrameTexture>) {
        let id = WidgetId(id.0);
        if let Some(widget) = self.widgets.borrow().get(&id) {
            if let Err(error) = widget.present_live_frame(texture) {
                eprintln!("Pinlet could not render the live frame for {id}: {error}");
            }
        }
    }

    pub(crate) fn rebuild_graphics(&self, gfx: &Arc<GfxDevice>) {
        for (id, widget) in self.widgets.borrow().iter() {
            if let Err(error) = widget.rebuild_graphics(gfx) {
                eprintln!("Pinlet could not rebuild the graphics surface for {id}: {error}");
            }
        }
    }

    pub(crate) fn show_widget_menu(
        &self,
        shortcut: Option<HotkeySpec>,
        before_open: impl FnOnce(),
    ) -> Option<AppEvent> {
        if self.selection.borrow().is_some()
            || self.screen_annotate.borrow().is_some()
            || self.scroll_capture.borrow().is_some()
        {
            return None;
        }
        let (id, (hwnd, anchor, state)) = self
            .widgets
            .borrow()
            .iter()
            .find_map(|(&id, widget)| widget.take_context_menu().map(|menu| (id, menu)))?;
        before_open();
        match context_menu::choose(hwnd, anchor, state, shortcut) {
            Ok(action) => action.map(|action| AppEvent::Widget {
                id,
                event: WidgetEvent::ContextAction(action),
            }),
            Err(error) => {
                eprintln!("Pinlet could not open the menu for {id}: {error}");
                None
            }
        }
    }
}

impl WindowOverlayEngine for WindowsOverlay {
    fn begin_selection(&mut self, req: SelectionRequest) -> Result<(), OverlayError> {
        if self.selection.borrow().is_some() || self.scroll_capture.borrow().is_some() {
            return Err(OverlayError::Busy);
        }
        let session = SelectionSession::open_with_waker(req, self.waker.clone())?;
        self.selection.replace(Some(session));
        Ok(())
    }

    fn cancel_selection(&mut self) {
        self.discard_selection();
    }

    fn create_widget(&mut self, spec: WidgetWindowSpec) -> Result<(), OverlayError> {
        let id = spec.state.id;
        if self.widgets.borrow().contains_key(&id) {
            return Err(OverlayError::Window(format!("Widget {id} already exists")));
        }
        let window = WidgetWindow::create(spec, Arc::clone(&self.sink))?;
        self.widgets.borrow_mut().insert(id, window);
        Ok(())
    }

    fn apply_patch(&mut self, id: WidgetId, patch: WidgetPatch) {
        if let Some(widget) = self.widgets.borrow().get(&id) {
            if let Err(error) = widget.apply_patch(patch) {
                eprintln!("Pinlet could not update {id}: {error}");
            }
        }
    }

    fn destroy_widget(&mut self, id: WidgetId) {
        let widget = self.widgets.borrow_mut().remove(&id);
        drop(widget);
    }

    fn read_widget_image(&mut self, id: WidgetId) -> Result<CpuImage, OverlayError> {
        let widgets = self.widgets.borrow();
        let widget = widgets
            .get(&id)
            .ok_or_else(|| OverlayError::Window(format!("Widget {id} is unavailable")))?;
        widget.read_image()
    }

    fn widget_ids(&self) -> Vec<WidgetId> {
        self.widgets.borrow().keys().copied().collect()
    }
}
