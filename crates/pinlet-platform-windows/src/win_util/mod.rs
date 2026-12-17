//! Shared Win32 interop and resource ownership.

pub mod lparam;
pub mod raii;
pub mod wndclass;
pub mod wstr;

use windows::{
    core::Result,
    Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        },
    },
};

/// Dynamically toggles the Win32 topmost Z-order of `hwnd` without stealing foreground focus
/// or altering extended window styles such as `WS_EX_NOACTIVATE`.
pub fn set_window_always_on_top(hwnd: HWND, always_on_top: bool) -> Result<()> {
    let order = if always_on_top {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    // SAFETY: Changes only the Z-order of a live HWND on the owning thread without activation.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(order),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    }
}
