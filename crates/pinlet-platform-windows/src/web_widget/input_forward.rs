use std::cell::Cell;

use pinlet_core::{
    geometry::PhysPoint,
    web::portal::{client_to_webview, PortalGeometry},
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2CompositionController, ICoreWebView2Controller, COREWEBVIEW2_MOUSE_EVENT_KIND,
    COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
};
use windows::core::Interface;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    UI::{
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture, TME_LEAVE},
        WindowsAndMessaging::*,
    },
};

use crate::{
    overlay::widget_proc::{track, MouseArea},
    win_util::lparam::{get_x_lparam, get_y_lparam, hiword, loword},
};

pub(super) const MOUSE_LEAVE: u32 = 0x02a3;
const BUTTON_MASK: u16 = 0x0073;
const VIRTUAL_KEY_MASK: u16 = BUTTON_MASK | 0x000c;

pub(super) struct InputForward {
    composition: ICoreWebView2CompositionController,
    inside: Cell<bool>,
    moving_focus: Cell<bool>,
}

impl InputForward {
    pub fn new(composition: ICoreWebView2CompositionController) -> Self {
        Self {
            composition,
            inside: Cell::new(false),
            moving_focus: Cell::new(false),
        }
    }

    /// Calls `ICoreWebView2Controller::MoveFocus(PROGRAMMATIC)` on the owning UI STA thread
    /// with a re-entrancy guard (invoked when the host HWND finishes `WM_SETFOCUS`).
    pub fn move_focus(&self) {
        if self.moving_focus.replace(true) {
            return;
        }
        if let Ok(controller) = self.composition.cast::<ICoreWebView2Controller>() {
            // SAFETY: The controller is live on the current STA UI thread.
            let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
        self.moving_focus.set(false);
    }

    pub fn message(
        &self,
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        geometry: &PortalGeometry,
    ) -> Option<LRESULT> {
        match message {
            WM_SETCURSOR if loword(lparam.0 as usize) == HTCLIENT as u16 => {
                let mut cursor = HCURSOR::default();
                // SAFETY: The controller is live on its STA and the cursor is borrowed from it.
                if unsafe { self.composition.Cursor(&mut cursor) }.is_ok() && !cursor.is_invalid() {
                    // SAFETY: The WebView2 controller owns the live cursor.
                    unsafe { SetCursor(Some(cursor)) };
                    return Some(LRESULT(1));
                }
                None
            }
            MOUSE_LEAVE | WM_CAPTURECHANGED => {
                self.leave();
                Some(LRESULT(0))
            }
            _ => {
                let event = mouse_event(message, wparam)?;
                let point = mouse_point(event.screen, lparam, |p| {
                    let mut point = POINT { x: p.x, y: p.y };
                    // SAFETY: The target HWND is live and point is writable.
                    unsafe { ScreenToClient(hwnd, &mut point) }
                        .as_bool()
                        .then_some(PhysPoint {
                            x: point.x,
                            y: point.y,
                        })
                })?;
                if event.capture == Capture::Start {
                    // SAFETY: This is the window handling the button-down on its input queue.
                    unsafe { SetCapture(hwnd) };
                }
                if !self.inside.replace(true) {
                    let _ = track(hwnd, MouseArea::Client, TME_LEAVE);
                }
                let p = client_to_webview(geometry, point);
                // SAFETY: Coordinates are physical pixels in WebView2 space on its owning STA.
                let _ = unsafe {
                    self.composition.SendMouseInput(
                        COREWEBVIEW2_MOUSE_EVENT_KIND(message as i32),
                        event.keys,
                        event.data,
                        POINT { x: p.x, y: p.y },
                    )
                };
                if event.capture == Capture::End {
                    self.release(hwnd);
                }
                Some(LRESULT(
                    if matches!(message, WM_XBUTTONDOWN | WM_XBUTTONUP | WM_XBUTTONDBLCLK) {
                        1
                    } else {
                        0
                    },
                ))
            }
        }
    }

    pub fn leave(&self) {
        if self.inside.replace(false) {
            // SAFETY: A leave event has zeroed parameters per WebView2's input contract.
            let _ = unsafe {
                self.composition.SendMouseInput(
                    COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
                    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(0),
                    0,
                    POINT::default(),
                )
            };
        }
    }

    pub fn release(&self, hwnd: HWND) {
        // SAFETY: Release only capture held by this window on the calling thread.
        unsafe {
            if GetCapture() == hwnd {
                let _ = ReleaseCapture();
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Capture {
    Start,
    End,
    Keep,
}

struct MouseEvent {
    screen: bool,
    keys: COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS,
    data: u32,
    capture: Capture,
}

fn mouse_event(message: u32, wparam: WPARAM) -> Option<MouseEvent> {
    let keys = loword(wparam.0);
    let high = hiword(wparam.0);
    let screen = matches!(message, WM_MOUSEWHEEL | WM_MOUSEHWHEEL);
    let capture = match message {
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_LBUTTONDBLCLK
        | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK | WM_XBUTTONDBLCLK => Capture::Start,
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP if keys & BUTTON_MASK == 0 => {
            Capture::End
        }
        WM_MOUSEMOVE | WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_LBUTTONUP | WM_RBUTTONUP
        | WM_MBUTTONUP | WM_XBUTTONUP => Capture::Keep,
        _ => return None,
    };
    let data = if screen {
        i32::from(high as i16) as u32
    } else if matches!(message, WM_XBUTTONDOWN | WM_XBUTTONUP | WM_XBUTTONDBLCLK) {
        u32::from(high)
    } else {
        0
    };
    Some(MouseEvent {
        screen,
        keys: COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(i32::from(keys & VIRTUAL_KEY_MASK)),
        data,
        capture,
    })
}

fn mouse_point(
    screen: bool,
    lparam: LPARAM,
    to_client: impl FnOnce(PhysPoint) -> Option<PhysPoint>,
) -> Option<PhysPoint> {
    let point = PhysPoint {
        x: get_x_lparam(lparam),
        y: get_y_lparam(lparam),
    };
    if screen {
        to_client(point)
    } else {
        Some(point)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pinlet_core::{
        geometry::{PhysSize, ScreenRect},
        web::CssPoint,
    };

    fn packed(x: i16, y: i16) -> LPARAM {
        LPARAM((u32::from(x as u16) | (u32::from(y as u16) << 16)) as isize)
    }

    #[test]
    fn if01_maps_client_coordinates_through_the_portal_offset() {
        let geometry = PortalGeometry {
            k: 1.5,
            render_k: 1.5,
            visual_scale: 1.0,
            bounds: PhysSize::new(900, 600),
            offset: PhysPoint { x: -150, y: -45 },
            clip: ScreenRect::new(0, 0, 360, 120),
            css_translate: CssPoint {
                x: -100.0,
                y: -30.0,
            },
            zoom_fallback: None,
            degrade: None,
        };
        let point = mouse_point(false, packed(32, 16), |_| {
            panic!("already client coordinates")
        })
        .unwrap();
        assert_eq!(
            client_to_webview(&geometry, point),
            PhysPoint { x: 182, y: 61 }
        );
    }

    #[test]
    fn if02_both_wheels_are_screen_coordinates_and_keep_signed_deltas() {
        for message in [WM_MOUSEWHEEL, WM_MOUSEHWHEEL] {
            let event =
                mouse_event(message, WPARAM(((-120i16 as u16 as usize) << 16) | 8)).unwrap();
            assert_eq!(event.data as i32, -120);
            assert_eq!(
                mouse_point(event.screen, packed(-1200, 310), |p| Some(PhysPoint {
                    x: p.x + 1280,
                    y: p.y - 300
                })),
                Some(PhysPoint { x: 80, y: 10 })
            );
        }
    }

    #[test]
    fn if03_passes_only_documented_mouse_key_bits_and_xbutton_id() {
        let event = mouse_event(WM_XBUTTONDOWN, WPARAM((2 << 16) | 0xffff)).unwrap();
        assert_eq!(event.keys.0, 0x007f);
        assert_eq!(event.data, 2);
    }

    #[test]
    fn if04_releases_capture_after_the_last_button_only() {
        assert_eq!(
            mouse_event(WM_LBUTTONDOWN, WPARAM(1)).unwrap().capture,
            Capture::Start
        );
        assert_eq!(
            mouse_event(WM_LBUTTONUP, WPARAM(2)).unwrap().capture,
            Capture::Keep
        );
        assert_eq!(
            mouse_event(WM_RBUTTONUP, WPARAM(0)).unwrap().capture,
            Capture::End
        );
    }

    #[test]
    fn if05_leave_is_separate_from_pointer_and_button_forwarding() {
        assert!(mouse_event(MOUSE_LEAVE, WPARAM(0)).is_none());
        assert!(mouse_event(WM_CAPTURECHANGED, WPARAM(0)).is_none());
        assert_eq!(COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE.0 as u32, MOUSE_LEAVE);
    }

    #[test]
    fn if06_negative_client_positions_sign_extend() {
        assert_eq!(
            mouse_point(false, packed(-7, -30), |_| None),
            Some(PhysPoint { x: -7, y: -30 })
        );
    }
}
