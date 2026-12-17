//! Child `EDIT` control subclassing and text/selection queries for the transparent text editor.
//!
//! Intercepts `Enter` (commit), `Shift+Enter` (newline), `Esc` (commit), `Ctrl+A` (select all),
//! and `Del` (`VK_DELETE`, discard entire active text box without leaving a residual item), while
//! leaving `Backspace` to the native `EDIT` control for single-character deletion.

use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{
            GetKeyState, VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_RETURN, VK_SHIFT,
        },
        WindowsAndMessaging::{
            CallWindowProcW, GetParent, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW,
            GetWindowTextW, PostMessageW, SendMessageW, SetWindowLongPtrW, GWLP_USERDATA,
            GWLP_WNDPROC, GW_OWNER, WM_CHAR, WM_CLEAR, WM_COMMAND, WM_CUT, WM_IME_COMPOSITION,
            WM_IME_ENDCOMPOSITION, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK,
            WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_PASTE,
            WM_UNDO, WNDPROC,
        },
    },
};

pub(super) const ID_COMMIT_TEXT: usize = 3101;
pub(super) const ID_EDIT_CONTROL: usize = 3102;
pub(super) const ID_SYNC_TEXT: usize = 3103;
pub(super) const ID_CANCEL_TEXT: usize = 3105;

const EM_GETSEL: u32 = 0x00B0;
const EM_SETSEL: u32 = 0x00B1;
const VK_A: u16 = 0x41;
const MK_LBUTTON_MASK: usize = 0x0001;

struct EditSubclassState {
    orig_proc: WNDPROC,
    ime_composing: bool,
}

/// Installs the UI-thread `EDIT` subclass procedure on `edit`.
///
/// # Safety
/// `edit` must be a live child `EDIT` HWND created on the current UI thread whose `GWLP_USERDATA`
/// is not owned by another subclass.
pub(super) unsafe fn install_edit_subclass(edit: HWND) {
    // SAFETY: Caller guarantees `edit` is a live child EDIT HWND on this UI thread.
    unsafe {
        let prev = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_subclass_proc as *const () as isize);
        let orig_proc: WNDPROC = std::mem::transmute::<isize, WNDPROC>(prev);
        let sub_state = Box::into_raw(Box::new(EditSubclassState {
            orig_proc,
            ime_composing: false,
        }));
        SetWindowLongPtrW(edit, GWLP_USERDATA, sub_state as isize);
    }
}

pub(super) fn read_edit_utf16(edit: HWND) -> Vec<u16> {
    if edit.0.is_null() {
        return Vec::new();
    }
    // SAFETY: Queries UTF-16 length and copies text from the live EDIT control on this UI thread.
    unsafe {
        let len = GetWindowTextLengthW(edit);
        if len <= 0 {
            return Vec::new();
        }
        let mut buf = vec![0_u16; len as usize + 1];
        let copied = GetWindowTextW(edit, &mut buf);
        buf.truncate(copied.max(0) as usize);
        buf
    }
}

pub(super) fn read_edit_selection(edit: HWND) -> (u32, u32) {
    let (mut s, mut e) = (0u32, 0u32);
    // SAFETY: Writable u32 pointers passed to EM_GETSEL on this UI thread.
    unsafe {
        let wp = WPARAM(&mut s as *mut u32 as usize);
        let lp = LPARAM(&mut e as *mut u32 as isize);
        SendMessageW(edit, EM_GETSEL, Some(wp), Some(lp));
    }
    (s, e)
}

fn post_parent_command(edit: HWND, cmd_id: usize) -> bool {
    // SAFETY: Reads parent popup HWND and posts async WM_COMMAND on this UI thread.
    unsafe {
        if let Ok(parent) = GetParent(edit) {
            let _ = PostMessageW(Some(parent), WM_COMMAND, WPARAM(cmd_id), LPARAM(0));
            return true;
        }
    }
    false
}

fn notify_parent_sync(edit: HWND) {
    // SAFETY: Queries live parent popup HWND and sends synchronous sync command on this UI thread.
    unsafe {
        if let Ok(parent) = GetParent(edit) {
            SendMessageW(
                parent,
                WM_COMMAND,
                Some(WPARAM(ID_SYNC_TEXT)),
                Some(LPARAM(0)),
            );
        }
    }
}

fn key_down(vk: u16) -> bool {
    // SAFETY: Queries the current UI thread's keyboard state for the given virtual key.
    unsafe { GetKeyState(i32::from(vk)) < 0 }
}

const SYNC_MESSAGES: [u32; 13] = [
    WM_KEYDOWN,
    WM_KEYUP,
    WM_CHAR,
    WM_IME_STARTCOMPOSITION,
    WM_IME_COMPOSITION,
    WM_IME_ENDCOMPOSITION,
    WM_LBUTTONDOWN,
    WM_LBUTTONUP,
    WM_LBUTTONDBLCLK,
    WM_PASTE,
    WM_CUT,
    WM_CLEAR,
    WM_UNDO,
];

unsafe extern "system" fn edit_subclass_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Reads the boxed EditSubclassState stored in GWLP_USERDATA during EDIT creation.
    let state_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut EditSubclassState;
    if state_ptr.is_null() {
        return LRESULT(0);
    }
    // SAFETY: Non-null pointer owned by this subclass until WM_NCDESTROY on this single UI thread.
    let (orig_proc, ime_composing) =
        unsafe { ((*state_ptr).orig_proc, (*state_ptr).ime_composing) };

    match message {
        WM_NCDESTROY => {
            // SAFETY: Clears GWLP_USERDATA, runs original teardown, and frees EditSubclassState.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let result = CallWindowProcW(orig_proc, hwnd, message, wparam, lparam);
                drop(Box::from_raw(state_ptr));
                return result;
            }
        }
        // SAFETY: Single-threaded UI mutation of subclass IME flag.
        WM_IME_STARTCOMPOSITION => unsafe { (*state_ptr).ime_composing = true },
        // SAFETY: Single-threaded UI mutation of subclass IME flag.
        WM_IME_ENDCOMPOSITION => unsafe { (*state_ptr).ime_composing = false },
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_DELETE.0 && !ime_composing && post_parent_command(hwnd, ID_CANCEL_TEXT) {
                return LRESULT(0);
            }
            if (vk == VK_ESCAPE.0 || (vk == VK_RETURN.0 && !key_down(VK_SHIFT.0) && !ime_composing))
                && post_parent_command(hwnd, ID_COMMIT_TEXT)
            {
                return LRESULT(0);
            }
            if vk == VK_A && key_down(VK_CONTROL.0) {
                // SAFETY: Selects all text inside this live multiline EDIT control.
                unsafe { SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1))) };
                notify_parent_sync(hwnd);
                return LRESULT(0);
            }
        }
        WM_CHAR => {
            let ch = wparam.0;
            if (ch == 0x0D && !key_down(VK_SHIFT.0) && !ime_composing)
                || ch == 0x0A
                || ch == usize::from(VK_ESCAPE.0)
                || ch == 0x01
            {
                return LRESULT(0);
            }
        }
        WM_MOUSEWHEEL => {
            // SAFETY: Forwards wheel zoom from child EDIT through popup to owner overlay HWND.
            unsafe {
                if let Ok(owner) = GetParent(hwnd).and_then(|p| GetWindow(p, GW_OWNER)) {
                    if !owner.0.is_null() {
                        let _ = PostMessageW(Some(owner), WM_MOUSEWHEEL, wparam, lparam);
                        return LRESULT(0);
                    }
                }
            }
        }
        _ => {}
    }

    // SAFETY: Forwards the message to the original system EDIT procedure.
    let result = unsafe { CallWindowProcW(orig_proc, hwnd, message, wparam, lparam) };
    if SYNC_MESSAGES.contains(&message)
        || (message == WM_MOUSEMOVE && (wparam.0 & MK_LBUTTON_MASK) != 0)
    {
        notify_parent_sync(hwnd);
    }
    result
}
