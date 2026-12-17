use std::{cell::RefCell, mem::size_of, rc::Weak};

use pinlet_core::{
    geometry::{PhysPoint, PhysSize},
    widget::{hit_test, HitMetrics, HitZone, Interaction},
};
use pinlet_ui::{
    input::{Key, Modifiers, NamedKey},
    settings::TitleBarHit,
    PointF, UiCursor, UiInput,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{ScreenToClient, ValidateRect},
    UI::{
        Input::KeyboardAndMouse::{
            GetCapture, GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE,
            TRACKMOUSEEVENT, VIRTUAL_KEY, VK_CONTROL, VK_F4, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        },
        WindowsAndMessaging::{
            GetWindowRect, LoadCursorW, SetCursor, SetWindowPos, HTBOTTOM, HTBOTTOMLEFT,
            HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
            IDC_ARROW, IDC_HAND, IDC_SIZEWE, MINMAXINFO, SIZE_MINIMIZED, SWP_NOACTIVATE,
            SWP_NOZORDER, WM_CANCELMODE, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DPICHANGED,
            WM_ENTERSIZEMOVE, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_KEYDOWN,
            WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
            WM_NCCALCSIZE, WM_NCHITTEST, WM_PAINT, WM_SETCURSOR, WM_SIZE, WM_SYSCHAR,
            WM_SYSKEYDOWN, WM_SYSKEYUP,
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

use super::{window, State, MIN_HEIGHT, MIN_WIDTH};

// winuser.h; the message is absent from the pinned projection.
const WM_MOUSELEAVE: u32 = 0x02a3;

pub(super) struct Procedure {
    state: Weak<RefCell<Option<State>>>,
    cursor: UiCursor,
    tracking: bool,
}

impl Procedure {
    pub(super) fn new(state: Weak<RefCell<Option<State>>>) -> Self {
        Self {
            state,
            cursor: UiCursor::Arrow,
            tracking: false,
        }
    }

    fn send_input(&mut self, state: &mut State, hwnd: HWND, input: UiInput) {
        if let Some(cursor) = state.input(hwnd, input) {
            if self.cursor != cursor {
                self.cursor = cursor;
                set_cursor(cursor);
            }
        }
        // SAFETY: Capture changes apply to the calling thread's live settings HWND.
        unsafe {
            let captured = GetCapture() == hwnd;
            match (captured, state.ui.has_pointer_capture()) {
                (false, true) => {
                    SetCapture(hwnd);
                }
                (true, false) => {
                    let _ = ReleaseCapture();
                }
                _ => {}
            }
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
            WM_GETMINMAXINFO if lparam.0 != 0 => {
                let dpi = window_dpi(hwnd).unwrap_or(96);
                // SAFETY: Win32 supplies an initialized writable MINMAXINFO in this message.
                let limits = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                limits.ptMinTrackSize.x = dip_to_px(MIN_WIDTH, dpi) as i32;
                limits.ptMinTrackSize.y = dip_to_px(MIN_HEIGHT, dpi) as i32;
                return Some(LRESULT(0));
            }
            _ => {}
        }
        let state = self.state.upgrade()?;
        let mut borrowed = state.try_borrow_mut().ok()?;
        let state = borrowed.as_mut()?;
        let input = match message {
            WM_NCHITTEST => return hit(hwnd, lparam, state),
            WM_SETCURSOR if i32::from(loword(lparam.0 as usize)) == HTCLIENT as i32 => {
                set_cursor(self.cursor);
                return Some(LRESULT(1));
            }
            WM_DPICHANGED => {
                let dpi = u32::from(loword(wparam.0));
                if lparam.0 != 0 {
                    // SAFETY: The suggested RECT is readable for this synchronous DPI message.
                    let rect = unsafe { *(lparam.0 as *const RECT) };
                    state.error = apply_dpi_rect(hwnd, rect, dpi).err();
                }
                state.draw_during_resize();
                return Some(LRESULT(0));
            }
            WM_ENTERSIZEMOVE => {
                self.tracking = false;
                self.send_input(state, hwnd, UiInput::PointerLeave);
                state.interactive_resize = true;
                return Some(LRESULT(0));
            }
            WM_EXITSIZEMOVE => {
                state.interactive_resize = false;
                state.dirty = true;
                return Some(LRESULT(0));
            }
            WM_SIZE => {
                state.minimized = wparam.0 == SIZE_MINIMIZED as usize;
                if state.minimized {
                    self.tracking = false;
                    self.send_input(state, hwnd, UiInput::PointerLeave);
                }
                state.dirty = !state.minimized;
                if state.interactive_resize {
                    state.draw_during_resize();
                }
                return Some(LRESULT(0));
            }
            WM_PAINT => {
                // SAFETY: Settings paints through DComp. Validate this live HWND's GDI region.
                let _ = unsafe { ValidateRect(Some(hwnd), None) };
                state.dirty = true;
                return Some(LRESULT(0));
            }
            WM_CLOSE => {
                self.tracking = false;
                self.send_input(state, hwnd, UiInput::PointerLeave);
                state.closing = true;
                return Some(LRESULT(0));
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                UiInput::PointerLeave
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEWHEEL => {
                if message == WM_MOUSEMOVE && !self.tracking {
                    self.tracking = track_leave(hwnd);
                }
                pointer(hwnd, message, wparam, lparam)?
            }
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
                let mods = modifiers();
                if message == WM_SYSKEYDOWN
                    && wparam.0 == usize::from(VK_F4.0)
                    && mods.contains(Modifiers::ALT)
                    && !state.ui.is_editing_hotkey()
                {
                    return None;
                }
                let key = key(wparam.0)?;
                if matches!(message, WM_KEYUP | WM_SYSKEYUP) {
                    UiInput::KeyUp {
                        key,
                        modifiers: mods,
                    }
                } else {
                    UiInput::KeyDown {
                        key,
                        modifiers: mods,
                        repeat: lparam.0 & (1 << 30) != 0,
                    }
                }
            }
            WM_CHAR | WM_SYSCHAR => return Some(LRESULT(0)),
            WM_CAPTURECHANGED | WM_CANCELMODE => UiInput::PointerCancel,
            WM_KILLFOCUS => UiInput::FocusLost,
            _ => return None,
        };
        self.send_input(state, hwnd, input);
        Some(LRESULT(0))
    }
}

fn hit(hwnd: HWND, lparam: LPARAM, state: &State) -> Option<LRESULT> {
    let mut rect = RECT::default();
    // SAFETY: GetWindowRect writes the live window's screen bounds into this local.
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    let bounds = screen_rect(rect)?;
    let local = PhysPoint {
        x: get_x_lparam(lparam).saturating_sub(bounds.x),
        y: get_y_lparam(lparam).saturating_sub(bounds.y),
    };
    let (size, scale) = window::dips(hwnd).ok()?;
    let point = PointF::new(local.x as f32 / scale, local.y as f32 / scale);
    let title = state.ui.title_bar_hit_test(point, size);
    if title == Some(TitleBarHit::Close) {
        return Some(LRESULT(HTCLIENT as isize));
    }
    let dpi = window_dpi(hwnd).unwrap_or(96);
    let zone = hit_test(
        PhysSize::new(bounds.w, bounds.h),
        local,
        HitMetrics {
            edge_px: dip_to_px(6.0, dpi),
            corner_px: dip_to_px(12.0, dpi),
        },
        Interaction::Normal,
    );
    let result = match zone {
        HitZone::TopLeft => HTTOPLEFT,
        HitZone::TopRight => HTTOPRIGHT,
        HitZone::BottomLeft => HTBOTTOMLEFT,
        HitZone::BottomRight => HTBOTTOMRIGHT,
        HitZone::Top => HTTOP,
        HitZone::Bottom => HTBOTTOM,
        HitZone::Left => HTLEFT,
        HitZone::Right => HTRIGHT,
        _ if title == Some(TitleBarHit::Drag) => HTCAPTION,
        _ => HTCLIENT,
    };
    Some(LRESULT(result as isize))
}

fn apply_dpi_rect(hwnd: HWND, rect: RECT, dpi: u32) -> windows::core::Result<()> {
    let w = rect
        .right
        .saturating_sub(rect.left)
        .max(dip_to_px(MIN_WIDTH, dpi) as i32);
    let h = rect
        .bottom
        .saturating_sub(rect.top)
        .max(dip_to_px(MIN_HEIGHT, dpi) as i32);
    // SAFETY: The suggested outer rect targets this live settings HWND and uses physical pixels.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            rect.left,
            rect.top,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
}

fn track_leave(hwnd: HWND) -> bool {
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    // SAFETY: This initialized tracker is valid for the synchronous call on the owner thread.
    unsafe { TrackMouseEvent(&mut track) }.is_ok()
}

fn pointer(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<UiInput> {
    let mut position = POINT {
        x: get_x_lparam(lparam),
        y: get_y_lparam(lparam),
    };
    if message == WM_MOUSEWHEEL {
        // SAFETY: Only wheel coordinates start in screen pixels. The local POINT is writable.
        if !unsafe { ScreenToClient(hwnd, &mut position) }.as_bool() {
            return None;
        }
    }
    let scale = crate::runtime::dpi::dpi_scale(window_dpi(hwnd)?);
    let point = PointF::new(position.x as f32 / scale, position.y as f32 / scale);
    Some(match message {
        WM_LBUTTONDOWN => UiInput::PointerDown(point),
        WM_LBUTTONUP => UiInput::PointerUp(point),
        WM_MOUSEWHEEL => UiInput::Wheel {
            position: point,
            notches: f32::from(hiword(wparam.0) as i16) / 120.0,
        },
        _ => UiInput::PointerMove(point),
    })
}

fn set_cursor(cursor: UiCursor) {
    let name = match cursor {
        UiCursor::Arrow => IDC_ARROW,
        UiCursor::Hand => IDC_HAND,
        UiCursor::ResizeHorizontal => IDC_SIZEWE,
    };
    // SAFETY: These standard shared cursors remain owned by Windows.
    unsafe {
        if let Ok(cursor) = LoadCursorW(None, name) {
            SetCursor(Some(cursor));
        }
    }
}

fn modifiers() -> Modifiers {
    let down = |key: VIRTUAL_KEY| {
        // SAFETY: Win32 reads key state for the message queue of the calling thread.
        (unsafe { GetKeyState(i32::from(key.0)) }) < 0
    };
    let mut mods = Modifiers::empty();
    mods.set(Modifiers::CTRL, down(VK_CONTROL));
    mods.set(Modifiers::ALT, down(VK_MENU));
    mods.set(Modifiers::SHIFT, down(VK_SHIFT));
    mods.set(Modifiers::WIN, down(VK_LWIN) || down(VK_RWIN));
    mods
}

fn key(vk: usize) -> Option<Key> {
    match vk {
        0x30..=0x39 | 0x41..=0x5a => Some(Key::Char(char::from(vk as u8))),
        0x70..=0x87 => Some(Key::F((vk - 0x6f) as u8)),
        _ => Some(Key::Named(match vk {
            0x08 => NamedKey::Backspace,
            0x09 => NamedKey::Tab,
            0x0d => NamedKey::Enter,
            0x1b => NamedKey::Escape,
            0x20 => NamedKey::Space,
            0x21 => NamedKey::PageUp,
            0x22 => NamedKey::PageDown,
            0x23 => NamedKey::End,
            0x24 => NamedKey::Home,
            0x25 => NamedKey::Left,
            0x26 => NamedKey::Up,
            0x27 => NamedKey::Right,
            0x28 => NamedKey::Down,
            0x2c => NamedKey::PrintScreen,
            0x2d => NamedKey::Insert,
            0x2e => NamedKey::Delete,
            _ => return None,
        })),
    }
}
