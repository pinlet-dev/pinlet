//! Low-level global mouse wheel hook (`WH_MOUSE_LL`) for triggering debounced scroll captures.

use std::sync::atomic::{AtomicU64, Ordering};

use windows::{
    core::Result,
    Win32::{
        Foundation::{LPARAM, LRESULT, WPARAM},
        UI::WindowsAndMessaging::{
            CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, WH_MOUSE_LL,
            WM_MOUSEWHEEL,
        },
    },
};

static WHEEL_SEQ: AtomicU64 = AtomicU64::new(0);

/// RAII guard for a `WH_MOUSE_LL` hook installed on the UI thread's message loop.
pub(super) struct MouseWheelHook {
    hook: HHOOK,
    last_seen: u64,
}

impl MouseWheelHook {
    /// Installs the low-level mouse wheel hook on the current UI thread.
    pub(super) fn install() -> Result<Self> {
        let last_seen = WHEEL_SEQ.load(Ordering::Acquire);
        // SAFETY: `low_level_mouse_proc` is a valid `HOOKPROC` that only increments an atomic
        // counter and delegates immediately to `CallNextHookEx`. `WH_MOUSE_LL` accepts `None`
        // for `hmod` and `0` for `dwThreadId` to observe global wheel events on this UI loop.
        let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0) }?;
        Ok(Self { hook, last_seen })
    }

    /// Returns `true` if one or more mouse wheel events occurred since the last check.
    pub(super) fn take_wheel_event(&mut self) -> bool {
        let current = WHEEL_SEQ.load(Ordering::Acquire);
        if current != self.last_seen {
            self.last_seen = current;
            true
        } else {
            false
        }
    }
}

impl Drop for MouseWheelHook {
    fn drop(&mut self) {
        if !self.hook.is_invalid() {
            // SAFETY: Unhooks the live `HHOOK` owned exclusively by this guard on the UI thread.
            let _ = unsafe { UnhookWindowsHookEx(self.hook) };
            self.hook = HHOOK::default();
        }
    }
}

unsafe extern "system" fn low_level_mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code >= 0 && wparam.0 as u32 == WM_MOUSEWHEEL {
        WHEEL_SEQ.fetch_add(1, Ordering::Release);
    }
    // SAFETY: Standard Win32 hook chaining; passes all parameters through unmodified.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
