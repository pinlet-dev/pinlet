use std::{cell::RefCell, rc::Weak, sync::Arc, time::Instant};

use pinlet_core::{
    controller::{AppEvent, WebEvent, WidgetAction, WidgetEvent},
    geometry::{PhysPoint, ScreenRect},
    web::{
        input_mode::WebInputMode,
        portal::{frame_for_k, k_for_frame, reveal_resize},
        CssRect,
    },
    widget::{constrain_aspect, hit_test_web, HitMetrics, Interaction, ResizeEdge, WidgetId},
};
use pinlet_platform::{web::GeometryCommit, EventSink};
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        UI::{
            Input::KeyboardAndMouse::{GetKeyState, TME_CANCEL, TME_LEAVE, VK_MENU, VK_SHIFT},
            WindowsAndMessaging::*,
        },
    },
};

use crate::{
    monitors::screen_rect,
    overlay::{
        widget_proc::{hit_result, min_max_info, resize_edge, track, MouseArea},
        widget_window::{native_rect, window_frame},
    },
    runtime::dpi::{dip_to_px, window_dpi},
    win_util::{
        lparam::{get_x_lparam, get_y_lparam, hiword, loword},
        wndclass::WindowProcedure,
    },
};

use super::window::WindowView;

const CLIENT_LEAVE: u32 = 0x02a3;
const MK_CONTROL: u16 = 0x0008;

pub(super) struct Procedure {
    id: WidgetId,
    sink: Arc<dyn EventSink>,
    view: Weak<RefCell<WindowView>>,
    initial: Option<(ScreenRect, CssRect)>,
    sizing: Option<Sizing>,
    mouse_area: Option<MouseArea>,
    wheel: i32,
}

struct Sizing {
    frame: ScreenRect,
    region: CssRect,
    reveal: bool,
}

impl Procedure {
    pub fn new(id: WidgetId, view: Weak<RefCell<WindowView>>, sink: Arc<dyn EventSink>) -> Self {
        Self {
            id,
            sink,
            view,
            initial: None,
            sizing: None,
            mouse_area: None,
            wheel: 0,
        }
    }

    fn emit(&self, event: WidgetEvent) {
        self.sink.send(AppEvent::Widget { id: self.id, event });
    }

    fn warn(&self, result: Result<()>) {
        if let Err(error) = result {
            eprintln!("Web widget {}: {:?}", self.id, error.code());
        }
    }

    fn on_sizing(
        &mut self,
        hwnd: HWND,
        edge: ResizeEdge,
        lparam: LPARAM,
        view: &mut WindowView,
    ) -> Option<LRESULT> {
        if view.state.interaction != Interaction::Normal {
            return None;
        }
        // SAFETY: WM_SIZING supplies a writable RECT. GetKeyState is local to this input queue.
        let (native, shift) = unsafe {
            (
                (lparam.0 as *mut RECT).as_mut()?,
                GetKeyState(i32::from(VK_SHIFT.0)) < 0,
            )
        };
        let proposed = screen_rect(*native)?;
        let current = window_frame(hwnd).ok()?;
        let sizing = self.sizing.get_or_insert(Sizing {
            frame: current,
            region: view.region,
            reveal: shift,
        });
        if sizing.reveal != shift {
            *sizing = Sizing {
                frame: current,
                region: view.region,
                reveal: shift,
            };
        }
        let frame = if shift {
            // Holding Shift freely crops/reveals the viewport region without reflow.
            let mut input = view.input(sizing.frame, true);
            input.region = sizing.region;
            let region = reveal_resize(&input, proposed.size(), edge);
            let k = k_for_frame(&sizing.region, sizing.frame.w);
            let size = frame_for_k(&region, k);
            view.region = region;
            let x = if matches!(
                edge,
                ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft
            ) {
                (proposed.right() - i64::from(size.w)) as i32
            } else {
                proposed.x
            };
            let y = if matches!(
                edge,
                ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight
            ) {
                (proposed.bottom() - i64::from(size.h)) as i32
            } else {
                proposed.y
            };
            ScreenRect::new(x, y, size.w, size.h)
        } else if view.state.lock_aspect {
            constrain_aspect(proposed, edge, view.region.w / view.region.h)
        } else {
            proposed
        };
        *native = native_rect(frame)?;
        Some(LRESULT(1))
    }

    fn on_drag_end(&mut self, hwnd: HWND, view: &mut WindowView) {
        self.sizing = None;
        if let (Some((before, region)), Ok(after)) = (self.initial.take(), window_frame(hwnd)) {
            if region != view.region {
                view.final_drag = true;
                self.sink.send(AppEvent::Web(WebEvent::RegionResized {
                    id: self.id,
                    frame: after,
                    region: view.region,
                }));
            } else if before.size() != after.size() {
                view.final_drag = true;
                self.emit(WidgetEvent::Resized(after));
            } else if before.origin() != after.origin() {
                view.final_drag = true;
                self.emit(WidgetEvent::Moved(after));
            }
        }
    }

    fn update_hover(&mut self, hwnd: HWND, area: MouseArea, view: &mut WindowView) {
        if view.state.interaction == Interaction::ClickThrough {
            return;
        }
        if self.mouse_area != Some(area) {
            if let Some(old) = self.mouse_area.replace(area) {
                self.warn(track(hwnd, old, TME_CANCEL | TME_LEAVE));
            }
            self.warn(track(hwnd, area, TME_LEAVE));
        }
        if !view.hovered {
            view.hovered = true;
            self.warn(view.redraw());
        }
    }

    fn on_wheel(&mut self, wparam: WPARAM, view: &WindowView) {
        if view.state.interaction == Interaction::ClickThrough {
            return;
        }
        self.wheel += i32::from(hiword(wparam.0) as i16);
        let notches = self.wheel / WHEEL_DELTA as i32;
        self.wheel %= WHEEL_DELTA as i32;
        if notches != 0 {
            self.emit(if loword(wparam.0) & MK_CONTROL == 0 {
                WidgetEvent::OpacityWheel { notches }
            } else {
                WidgetEvent::ScaleWheel { notches }
            });
        }
    }
}

impl WindowProcedure for Procedure {
    fn message(
        &mut self,
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_NCCALCSIZE => return Some(LRESULT(0)),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_GETMINMAXINFO => return min_max_info(lparam),
            _ => {}
        }
        let view = self.view.upgrade()?;
        let mut view = view.try_borrow_mut().ok()?;
        if matches!(message, WM_MOUSEMOVE | WM_NCMOUSEMOVE) {
            view.last_hover_at = Some(Instant::now());
        }
        let mode = view
            .input_channel
            .as_ref()
            .filter(|_| view.state.interaction != Interaction::ClickThrough)
            .map_or(WebInputMode::Pin, |input| input.mode.get());

        if message == WM_MOUSEMOVE {
            self.update_hover(hwnd, MouseArea::Client, &mut view);
        }

        if let Some(input) = view
            .input_channel
            .as_ref()
            .filter(|_| view.state.interaction != Interaction::ClickThrough)
        {
            let result = input.message(hwnd, message, wparam, lparam, &view.geometry, |req| {
                self.sink
                    .send(AppEvent::Web(req.map_or(WebEvent::PlatformWork, |req| {
                        WebEvent::Mode { id: self.id, req }
                    })));
            });
            if result.is_some() {
                return result;
            }
        }
        match message {
            WM_MOUSEACTIVATE => Some(LRESULT(if mode == WebInputMode::Interactive {
                MA_ACTIVATE
            } else {
                MA_NOACTIVATE
            } as isize)),
            WM_NCHITTEST => {
                let frame = window_frame(hwnd).ok()?;
                let point = PhysPoint {
                    x: get_x_lparam(lparam).saturating_sub(frame.x),
                    y: get_y_lparam(lparam).saturating_sub(frame.y),
                };
                let metrics = HitMetrics {
                    edge_px: dip_to_px(6.0, view.dpi).max(3),
                    corner_px: dip_to_px(14.0, view.dpi).max(3),
                };
                // SAFETY: GetKeyState reads the Alt key on this UI input queue.
                let alt = unsafe { GetKeyState(i32::from(VK_MENU.0)) } < 0;
                let zone = hit_test_web(
                    frame.size(),
                    point,
                    metrics,
                    view.state.interaction,
                    mode,
                    alt,
                );
                Some(hit_result(zone))
            }
            WM_ENTERSIZEMOVE => {
                self.initial = window_frame(hwnd).ok().map(|frame| (frame, view.region));
                Some(LRESULT(0))
            }
            WM_SIZING => self.on_sizing(hwnd, resize_edge(wparam.0 as u32)?, lparam, &mut view),
            WM_EXITSIZEMOVE => {
                self.on_drag_end(hwnd, &mut view);
                Some(LRESULT(0))
            }
            WM_WINDOWPOSCHANGED => {
                if let Ok(frame) = window_frame(hwnd) {
                    if frame.size() != view.state.frame.size() || self.sizing.is_some() {
                        self.warn(view.update_geometry(None, frame, GeometryCommit::Live));
                    } else {
                        view.state.frame = frame;
                    }
                }
                None
            }
            WM_DPICHANGED => {
                view.dpi = window_dpi(hwnd).unwrap_or(u32::from(loword(wparam.0)).max(1));
                self.warn(view.refresh_corner_radius());
                self.warn(view.redraw());
                if mode == WebInputMode::Interactive {
                    view.final_drag = true;
                    self.sink.send(AppEvent::Web(WebEvent::PlatformWork));
                }
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                self.on_wheel(wparam, &view);
                Some(LRESULT(0))
            }
            WM_NCLBUTTONDBLCLK => {
                if wparam.0 == HTCAPTION as usize && view.state.interaction == Interaction::Normal {
                    self.emit(WidgetEvent::ContextAction(WidgetAction::ResetScale));
                }
                Some(LRESULT(0))
            }
            WM_CONTEXTMENU | WM_NCRBUTTONUP => {
                if mode == WebInputMode::Interactive && message == WM_CONTEXTMENU {
                    return Some(LRESULT(0));
                }
                if view.state.interaction != Interaction::ClickThrough {
                    let point = PhysPoint {
                        x: get_x_lparam(lparam),
                        y: get_y_lparam(lparam),
                    };
                    view.context_anchor = Some(if point.x == -1 && point.y == -1 {
                        window_frame(hwnd).ok()?.center()
                    } else {
                        point
                    });
                    self.sink.send(AppEvent::Web(WebEvent::PlatformWork));
                }
                Some(LRESULT(0))
            }
            WM_NCMOUSEMOVE => {
                self.update_hover(hwnd, MouseArea::NonClient, &mut view);
                None
            }
            CLIENT_LEAVE | WM_NCMOUSELEAVE => {
                let area = if message == CLIENT_LEAVE {
                    MouseArea::Client
                } else {
                    MouseArea::NonClient
                };
                if self.mouse_area == Some(area) {
                    self.mouse_area = None;
                    view.hovered = false;
                    self.warn(view.redraw());
                }
                Some(LRESULT(0))
            }
            WM_SHOWWINDOW if wparam.0 == 0 => {
                if let Some(area) = self.mouse_area.take() {
                    self.warn(track(hwnd, area, TME_CANCEL | TME_LEAVE));
                }
                view.context_anchor = None;
                view.hovered = false;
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
