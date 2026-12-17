use std::{cell::RefCell, mem::size_of, rc::Weak, sync::Arc};

use pinlet_core::{
    controller::{AppEvent, WidgetAction, WidgetEvent},
    geometry::{PhysPoint, ScreenRect},
    widget::{
        constrain_aspect, hit_test, HitMetrics, HitZone, Interaction, ResizeEdge, WidgetId,
        MIN_WIDGET_SIDE,
    },
};
use pinlet_platform::EventSink;
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        UI::{
            Input::KeyboardAndMouse::{
                GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_CANCEL, TME_LEAVE,
                TME_NONCLIENT, TRACKMOUSEEVENT, TRACKMOUSEEVENT_FLAGS, VK_ESCAPE, VK_SHIFT,
            },
            WindowsAndMessaging::{
                GetSystemMetrics, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT,
                HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HTTRANSPARENT, MA_NOACTIVATE,
                MINMAXINFO, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, WHEEL_DELTA, WMSZ_BOTTOM,
                WMSZ_BOTTOMLEFT, WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP, WMSZ_TOPLEFT,
                WMSZ_TOPRIGHT, WM_CLOSE, WM_CONTEXTMENU, WM_DPICHANGED, WM_ENTERSIZEMOVE,
                WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDBLCLK,
                WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL,
                WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCMOUSELEAVE,
                WM_NCMOUSEMOVE, WM_NCRBUTTONUP, WM_RBUTTONUP, WM_SHOWWINDOW, WM_SIZING,
                WM_WINDOWPOSCHANGED,
            },
        },
    },
};

use crate::{
    monitors::screen_rect,
    runtime::dpi::{dip_to_px, window_dpi},
    win_util::{
        lparam::{get_x_lparam, get_y_lparam, hiword, loword},
        wndclass::WindowProcedure,
    },
};

use super::widget_window::{native_rect, window_frame, WidgetView};

// The generated bindings gate these two user32 constants behind other features.
const MK_CONTROL: u16 = 0x0008;
const WM_MOUSELEAVE: u32 = 0x02a3;

pub(super) struct WidgetProcedure {
    id: WidgetId,
    sink: Arc<dyn EventSink>,
    view: Weak<RefCell<WidgetView>>,
    wheel_remainder: i32,
    initial_drag_frame: Option<ScreenRect>,
    tracked_mouse: Option<MouseArea>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MouseArea {
    Client,
    NonClient,
}

impl WidgetProcedure {
    pub(super) fn new(
        id: WidgetId,
        sink: Arc<dyn EventSink>,
        view: Weak<RefCell<WidgetView>>,
    ) -> Self {
        Self {
            id,
            sink,
            view,
            wheel_remainder: 0,
            initial_drag_frame: None,
            tracked_mouse: None,
        }
    }

    fn emit(&self, event: WidgetEvent) {
        self.sink.send(AppEvent::Widget { id: self.id, event });
    }

    fn log_failure(&self, result: Result<()>) {
        if let Err(error) = result {
            eprintln!("Pinlet widget {}: {error}", self.id);
        }
    }

    fn on_wheel(&mut self, wparam: WPARAM, interaction: Interaction) {
        if interaction == Interaction::ClickThrough {
            return;
        }
        self.wheel_remainder += i32::from(hiword(wparam.0) as i16);
        let notches = self.wheel_remainder / WHEEL_DELTA as i32;
        self.wheel_remainder %= WHEEL_DELTA as i32;
        if notches != 0 {
            let event = if loword(wparam.0) & MK_CONTROL == 0 {
                WidgetEvent::OpacityWheel { notches }
            } else {
                WidgetEvent::ScaleWheel { notches }
            };
            self.emit(event);
        }
    }

    fn on_sizing(&self, view: &WidgetView, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        // SAFETY: GetKeyState reads the Shift state for the thread handling the drag.
        let shift = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
        let lock_aspect = view.window_monitor || (view.lock_aspect && !shift);
        if !lock_aspect || view.interaction != Interaction::Normal {
            return None;
        }
        let edge = resize_edge(wparam.0 as u32)?;
        // SAFETY: WM_SIZING provides a writable proposed RECT for this callback.
        let proposed = unsafe { (lparam.0 as *mut RECT).as_mut() }?;
        let frame = constrain_aspect(screen_rect(*proposed)?, edge, view.source_aspect);
        *proposed = native_rect(frame)?;
        Some(LRESULT(1))
    }

    fn on_exit_size_move(&mut self, hwnd: HWND, view: &mut WidgetView) {
        view.interactive = false;
        self.log_failure(view.redraw());
        if let (Some(before), Ok(after)) = (self.initial_drag_frame.take(), window_frame(hwnd)) {
            if before.size() != after.size() {
                self.emit(WidgetEvent::Resized(after));
            } else if before.origin() != after.origin() {
                self.emit(WidgetEvent::Moved(after));
            }
        }
    }

    fn on_mouse_move(&mut self, hwnd: HWND, area: MouseArea, view: &mut WidgetView) {
        if view.interaction == Interaction::ClickThrough {
            return;
        }
        if self.tracked_mouse != Some(area) {
            self.clear_tracking(hwnd);
            let result = track(hwnd, area, TME_LEAVE);
            if result.is_err() {
                self.log_failure(result);
                return;
            }
            self.tracked_mouse = Some(area);
        }
        self.log_failure(view.set_hover(true));
    }

    fn clear_tracking(&mut self, hwnd: HWND) {
        if let Some(area) = self.tracked_mouse.take() {
            self.log_failure(track(hwnd, area, TME_CANCEL | TME_LEAVE));
        }
    }
}

impl WindowProcedure for WidgetProcedure {
    fn message(
        &mut self,
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        let view = self.view.upgrade();
        // Window creation and destruction can ask for these without presentation resources.
        match message {
            WM_NCCALCSIZE => return Some(LRESULT(0)),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_GETMINMAXINFO => return min_max_info(lparam),
            WM_NCDESTROY => {
                self.clear_tracking(hwnd);
                if let Some(view) = &view {
                    if let Ok(mut view) = view.try_borrow_mut() {
                        view.renderer.take();
                    }
                }
                return None;
            }
            _ => {}
        }
        let view = view?;
        // A frame can be presented by the outer UI loop while Win32 is
        // delivering a synchronous callback to this window.
        let mut view = view.try_borrow_mut().ok()?;

        match message {
            WM_NCHITTEST => {
                if view.annotations.active {
                    return Some(LRESULT(HTCLIENT as isize));
                }
                let frame = window_frame(hwnd).ok()?;
                let local = PhysPoint {
                    x: get_x_lparam(lparam).saturating_sub(frame.x),
                    y: get_y_lparam(lparam).saturating_sub(frame.y),
                };
                let metrics = HitMetrics {
                    edge_px: dip_to_px(6.0, view.dpi).max(3),
                    corner_px: dip_to_px(14.0, view.dpi).max(3),
                };
                Some(hit_result(hit_test(
                    frame.size(),
                    local,
                    metrics,
                    view.interaction,
                )))
            }
            WM_SIZING => self.on_sizing(&view, wparam, lparam),
            WM_WINDOWPOSCHANGED => {
                self.log_failure(view.sync_client_size(hwnd));
                None
            }
            WM_ENTERSIZEMOVE => {
                self.initial_drag_frame = window_frame(hwnd).ok();
                view.interactive = true;
                Some(LRESULT(0))
            }
            WM_EXITSIZEMOVE => {
                self.on_exit_size_move(hwnd, &mut view);
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                if let Some(dpi) = window_dpi(hwnd).or_else(|| {
                    let dpi = u32::from(loword(wparam.0));
                    (dpi != 0).then_some(dpi)
                }) {
                    view.dpi = dpi;
                }
                self.log_failure(view.redraw());
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                self.on_wheel(wparam, view.interaction);
                Some(LRESULT(0))
            }
            WM_LBUTTONDBLCLK => {
                if !view.live && !view.window_monitor && !view.annotations.active {
                    self.emit(WidgetEvent::CloseRequested);
                }
                Some(LRESULT(0))
            }
            WM_NCLBUTTONDBLCLK => {
                if wparam.0 == HTCAPTION as usize && view.interaction == Interaction::Normal {
                    if !view.live && !view.window_monitor {
                        self.emit(WidgetEvent::CloseRequested);
                    } else {
                        self.emit(WidgetEvent::ContextAction(WidgetAction::ResetScale));
                    }
                }
                Some(LRESULT(0))
            }
            WM_CONTEXTMENU | WM_NCRBUTTONUP
                if message == WM_CONTEXTMENU || wparam.0 == HTCAPTION as usize =>
            {
                if view.interaction != Interaction::ClickThrough {
                    let mut anchor = PhysPoint {
                        x: get_x_lparam(lparam),
                        y: get_y_lparam(lparam),
                    };
                    if message == WM_CONTEXTMENU && anchor == (PhysPoint { x: -1, y: -1 }) {
                        anchor = window_frame(hwnd).ok()?.center();
                    }
                    // Track the menu after returning to the outer UI loop.
                    view.context_anchor = Some(anchor);
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN if view.annotations.active => {
                if let Ok(frame) = window_frame(hwnd) {
                    let (nx, ny) = (
                        get_x_lparam(lparam) as f32 / frame.w.max(1) as f32,
                        get_y_lparam(lparam) as f32 / frame.h.max(1) as f32,
                    );
                    view.annotations.begin_stroke(nx, ny);
                    // SAFETY: Captures mouse drag for this live widget window on the UI thread.
                    unsafe { SetCapture(hwnd) };
                    self.log_failure(view.redraw());
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP if view.annotations.active => {
                view.annotations.finish_stroke();
                // SAFETY: Releases capture set during annotation stroke on this UI thread.
                let _ = unsafe { ReleaseCapture() };
                self.log_failure(view.redraw());
                Some(LRESULT(0))
            }
            WM_RBUTTONUP if view.annotations.active => {
                if view.annotations.undo() {
                    self.log_failure(view.redraw());
                }
                Some(LRESULT(0))
            }
            WM_KEYDOWN if view.annotations.active && wparam.0 == usize::from(VK_ESCAPE.0) => {
                view.annotations.exit();
                self.log_failure(view.redraw());
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE if view.annotations.active => {
                if let Ok(frame) = window_frame(hwnd) {
                    let (nx, ny) = (
                        get_x_lparam(lparam) as f32 / frame.w.max(1) as f32,
                        get_y_lparam(lparam) as f32 / frame.h.max(1) as f32,
                    );
                    view.annotations.push_point(nx, ny);
                    self.log_failure(view.redraw());
                }
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
                let area = if message == WM_MOUSEMOVE {
                    MouseArea::Client
                } else {
                    MouseArea::NonClient
                };
                self.on_mouse_move(hwnd, area, &mut view);
                None
            }
            WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
                let area = if message == WM_MOUSELEAVE {
                    MouseArea::Client
                } else {
                    MouseArea::NonClient
                };
                if self.tracked_mouse == Some(area) {
                    self.tracked_mouse = None;
                    self.log_failure(view.set_hover(false));
                }
                Some(LRESULT(0))
            }
            WM_SHOWWINDOW if wparam.0 == 0 => {
                self.clear_tracking(hwnd);
                view.context_anchor = None;
                self.log_failure(view.set_hover(false));
                None
            }
            WM_CLOSE => {
                self.emit(WidgetEvent::CloseRequested);
                Some(LRESULT(0))
            }
            _ => None,
        }
    }
}

pub(crate) fn min_max_info(lparam: LPARAM) -> Option<LRESULT> {
    // SAFETY: WM_GETMINMAXINFO supplies a writable MINMAXINFO for this callback.
    let info = unsafe { (lparam.0 as *mut MINMAXINFO).as_mut() }?;
    let min = MIN_WIDGET_SIDE as i32;
    info.ptMinTrackSize.x = min;
    info.ptMinTrackSize.y = min;
    // SAFETY: These metric indices read the virtual-desktop extents in physical pixels.
    unsafe {
        info.ptMaxTrackSize.x = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(min);
        info.ptMaxTrackSize.y = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(min);
    }
    Some(LRESULT(0))
}

pub(crate) fn track(hwnd: HWND, area: MouseArea, flags: TRACKMOUSEEVENT_FLAGS) -> Result<()> {
    let mut tracking = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: if area == MouseArea::NonClient {
            flags | TME_NONCLIENT
        } else {
            flags
        },
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    // SAFETY: The structure is initialized and the HWND is owned by the callback thread.
    unsafe { TrackMouseEvent(&mut tracking) }
}

pub(crate) fn hit_result(zone: HitZone) -> LRESULT {
    let code = match zone {
        HitZone::Body => HTCAPTION,
        HitZone::Left => HTLEFT,
        HitZone::Right => HTRIGHT,
        HitZone::Top => HTTOP,
        HitZone::Bottom => HTBOTTOM,
        HitZone::TopLeft => HTTOPLEFT,
        HitZone::TopRight => HTTOPRIGHT,
        HitZone::BottomLeft => HTBOTTOMLEFT,
        HitZone::BottomRight => HTBOTTOMRIGHT,
        HitZone::Locked => HTCLIENT,
        HitZone::Passthrough => return LRESULT(HTTRANSPARENT as isize),
    };
    LRESULT(code as isize)
}

pub(crate) fn resize_edge(edge: u32) -> Option<ResizeEdge> {
    Some(match edge {
        WMSZ_LEFT => ResizeEdge::Left,
        WMSZ_RIGHT => ResizeEdge::Right,
        WMSZ_TOP => ResizeEdge::Top,
        WMSZ_BOTTOM => ResizeEdge::Bottom,
        WMSZ_TOPLEFT => ResizeEdge::TopLeft,
        WMSZ_TOPRIGHT => ResizeEdge::TopRight,
        WMSZ_BOTTOMLEFT => ResizeEdge::BottomLeft,
        WMSZ_BOTTOMRIGHT => ResizeEdge::BottomRight,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, sync::Mutex};

    use pinlet_core::widget::{Opacity, SourceHealth};

    use super::*;
    use crate::overlay::annotate::AnnotationCanvas;

    #[derive(Default)]
    struct Sink(Mutex<Vec<AppEvent>>);

    impl EventSink for Sink {
        fn send(&self, event: AppEvent) {
            self.0.lock().unwrap().push(event);
        }
    }

    fn test_view(live: bool, window_monitor: bool) -> Rc<RefCell<WidgetView>> {
        Rc::new(RefCell::new(WidgetView {
            renderer: None,
            interaction: Interaction::Normal,
            lock_aspect: true,
            dpi: 96,
            interactive: false,
            context_anchor: None,
            live,
            window_monitor,
            source_cloaked: false,
            monitor_frozen: false,
            source_aspect: 1.0,
            use_composition_clip: false,
            opacity: Opacity::default(),
            always_on_top: true,
            health: SourceHealth::Ok,
            hovered: false,
            annotations: AnnotationCanvas::default(),
        }))
    }

    #[test]
    fn static_widget_double_click_closes_while_live_widget_resets_scale() {
        let sink = Arc::new(Sink::default());
        let static_view = test_view(false, false);
        let mut proc = WidgetProcedure::new(WidgetId(7), sink.clone(), Rc::downgrade(&static_view));
        proc.message(HWND::default(), WM_LBUTTONDBLCLK, WPARAM(0), LPARAM(0));
        proc.message(
            HWND::default(),
            WM_NCLBUTTONDBLCLK,
            WPARAM(HTCAPTION as usize),
            LPARAM(0),
        );
        let events = std::mem::take(&mut *sink.0.lock().unwrap());
        assert_eq!(
            events,
            vec![
                AppEvent::Widget {
                    id: WidgetId(7),
                    event: WidgetEvent::CloseRequested,
                },
                AppEvent::Widget {
                    id: WidgetId(7),
                    event: WidgetEvent::CloseRequested,
                },
            ]
        );

        let live_view = test_view(true, false);
        let mut live_proc =
            WidgetProcedure::new(WidgetId(8), sink.clone(), Rc::downgrade(&live_view));
        live_proc.message(HWND::default(), WM_LBUTTONDBLCLK, WPARAM(0), LPARAM(0));
        live_proc.message(
            HWND::default(),
            WM_NCLBUTTONDBLCLK,
            WPARAM(HTCAPTION as usize),
            LPARAM(0),
        );
        let events = std::mem::take(&mut *sink.0.lock().unwrap());
        assert_eq!(
            events,
            vec![AppEvent::Widget {
                id: WidgetId(8),
                event: WidgetEvent::ContextAction(WidgetAction::ResetScale),
            }]
        );
    }
}
