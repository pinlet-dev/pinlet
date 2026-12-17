//! Clipboard-preserving `Ctrl+L` + `Ctrl+C` fallback for foreground browser URL extraction
//! when UI Automation does not return a URL within the 20ms budget.

use std::{mem::size_of, ptr, thread, time::Duration};

use pinlet_core::web::{normalize_browser_url, WebUrl};
use windows::{
    core::Owned,
    Win32::{
        Foundation::{HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
                IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE},
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
                KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LMENU,
                VK_LSHIFT, VK_LWIN, VK_MENU, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
            },
            WindowsAndMessaging::GetForegroundWindow,
        },
    },
};

const CF_UNICODETEXT: u32 = 13;
const VK_C: VIRTUAL_KEY = VIRTUAL_KEY(0x43);
const VK_L: VIRTUAL_KEY = VIRTUAL_KEY(0x4C);
const VK_W: VIRTUAL_KEY = VIRTUAL_KEY(0x57);

/// Extracts the active browser tab URL by backing up the clipboard, simulating `Ctrl+L` + `Ctrl+C`
/// against `browser_hwnd`, and immediately restoring the original clipboard text.
pub(crate) fn extract_url_via_clipboard(browser_hwnd: HWND) -> Option<WebUrl> {
    // SAFETY: Read-only foreground query on the UI thread.
    if unsafe { GetForegroundWindow() } != browser_hwnd {
        return None;
    }

    let backup = read_clipboard_utf16();
    // SAFETY: GetClipboardSequenceNumber is a lock-free Win32 query.
    let seq_before = unsafe { GetClipboardSequenceNumber() };

    release_held_hotkey_modifiers();
    send_ctrl_combo(VK_L);
    thread::sleep(Duration::from_millis(25));
    send_ctrl_combo(VK_C);

    let mut copied = None;
    for _ in 0..9 {
        thread::sleep(Duration::from_millis(10));
        // SAFETY: Lock-free sequence counter query.
        if unsafe { GetClipboardSequenceNumber() } != seq_before {
            copied = read_clipboard_string();
            break;
        }
    }

    // Dismiss address-bar focus highlight cleanly without changing the page.
    send_key_tap(VK_ESCAPE);

    // Immediately restore the user's previous clipboard contents.
    // SAFETY: Lock-free sequence check before restoring clipboard.
    let seq_after = unsafe { GetClipboardSequenceNumber() };
    if seq_after != seq_before {
        restore_clipboard_utf16(backup.as_deref());
    }

    copied.as_deref().and_then(normalize_browser_url)
}

fn release_held_hotkey_modifiers() {
    let candidates = [
        VK_MENU, VK_LMENU, VK_RMENU, VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN, VK_W,
    ];
    let mut events = Vec::with_capacity(candidates.len());
    for vk in candidates {
        // SAFETY: GetAsyncKeyState is a read-only hardware key state query.
        if unsafe { GetAsyncKeyState(i32::from(vk.0)) } < 0 {
            events.push(key_input(vk, KEYEVENTF_KEYUP));
        }
    }
    send_inputs(&events);
}

fn send_ctrl_combo(key: VIRTUAL_KEY) {
    let inputs = [
        key_input(VK_CONTROL, KEYBD_EVENT_FLAGS(0)),
        key_input(key, KEYBD_EVENT_FLAGS(0)),
        key_input(key, KEYEVENTF_KEYUP),
        key_input(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    send_inputs(&inputs);
}

fn send_key_tap(key: VIRTUAL_KEY) {
    let inputs = [
        key_input(key, KEYBD_EVENT_FLAGS(0)),
        key_input(key, KEYEVENTF_KEYUP),
    ];
    send_inputs(&inputs);
}

fn key_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send_inputs(inputs: &[INPUT]) {
    if inputs.is_empty() {
        return;
    }
    // SAFETY: `inputs` is a valid contiguous slice of initialized `INPUT` structs.
    let _ = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Option<Self> {
        for _ in 0..4 {
            // SAFETY: Opening clipboard with NULL owner for a brief read/restore transaction.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Self);
            }
            thread::sleep(Duration::from_millis(4));
        }
        None
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: Paired with a successful `OpenClipboard` call on this thread.
        let _ = unsafe { CloseClipboard() };
    }
}

fn read_clipboard_utf16() -> Option<Vec<u16>> {
    // SAFETY: Standard clipboard format availability query.
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) }.is_err() {
        return None;
    }
    let _guard = ClipboardGuard::open()?;
    // SAFETY: Clipboard is open on this thread; returned handle is owned by the clipboard.
    let handle = unsafe { GetClipboardData(CF_UNICODETEXT) }.ok()?;
    let global = HGLOBAL(handle.0);
    // SAFETY: `global` is a valid clipboard global memory handle for `CF_UNICODETEXT`.
    let bytes = unsafe { GlobalSize(global) };
    if bytes < 2 {
        return None;
    }
    // SAFETY: Locks clipboard memory while copying into an owned Rust Vec<u16>.
    let ptr = unsafe { GlobalLock(global) };
    if ptr.is_null() {
        return None;
    }
    let count = bytes / 2;
    // SAFETY: `ptr` points to at least `count` u16 values while locked.
    let slice = unsafe { std::slice::from_raw_parts(ptr.cast::<u16>(), count) };
    let end = slice
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(slice.len());
    let mut owned = Vec::with_capacity(end + 1);
    owned.extend_from_slice(&slice[..end]);
    owned.push(0);
    // SAFETY: Paired with `GlobalLock` above.
    let _ = unsafe { GlobalUnlock(global) };
    Some(owned)
}

fn read_clipboard_string() -> Option<String> {
    let wide = read_clipboard_utf16()?;
    let end = wide.iter().position(|&u| u == 0).unwrap_or(wide.len());
    Some(String::from_utf16_lossy(&wide[..end]))
}

fn restore_clipboard_utf16(backup: Option<&[u16]>) {
    let Some(_guard) = ClipboardGuard::open() else {
        return;
    };
    // SAFETY: Clipboard is open on this thread.
    if unsafe { EmptyClipboard() }.is_err() {
        return;
    }
    let Some(units) = backup else {
        return;
    };
    let byte_len = units.len().saturating_mul(2);
    if byte_len == 0 {
        return;
    }
    // SAFETY: Allocates moveable global memory owned by `Owned<HGLOBAL>` until handed off.
    let Ok(global) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) }) else {
        return;
    };
    // SAFETY: `global` is a freshly allocated HGLOBAL owned exclusively by this scope.
    let owned = unsafe { Owned::new(global) };
    // SAFETY: Locks freshly allocated memory of `byte_len` bytes.
    let dst = unsafe { GlobalLock(*owned) };
    if dst.is_null() {
        return;
    }
    // SAFETY: Both pointers are valid for `byte_len` bytes and non-overlapping.
    unsafe {
        ptr::copy_nonoverlapping(units.as_ptr().cast::<u8>(), dst.cast::<u8>(), byte_len);
        let _ = GlobalUnlock(*owned);
    }
    // SAFETY: Transfers ownership of `*owned` to the Windows clipboard on success.
    if unsafe { SetClipboardData(CF_UNICODETEXT, Some(HANDLE(owned.0))) }.is_ok() {
        std::mem::forget(owned);
    }
}
