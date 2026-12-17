//! Capture visibility for Pinlet's top-level windows on their owning UI thread.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use windows::{
    core::Result,
    Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE},
    },
};

type WindowHandle = Cell<Option<HWND>>;

thread_local! {
    static EXCLUDED: Cell<bool> = const { Cell::new(true) };
    static WINDOWS: RefCell<Vec<Weak<WindowHandle>>> = const { RefCell::new(Vec::new()) };
}

/// Applies the setting to every live managed window and to future windows on this thread.
pub fn set_excluded(excluded: bool) -> Result<()> {
    EXCLUDED.set(excluded);
    // Release the registry borrow before calling Win32, which can reenter the window procedure.
    let windows = WINDOWS.with(|windows| windows.borrow().clone());
    let mut first_error = None;
    for window in windows.iter().filter_map(Weak::upgrade) {
        if let Some(hwnd) = window.get() {
            if let Err(error) = apply(hwnd) {
                first_error.get_or_insert(error);
            }
        }
    }
    first_error.map_or(Ok(()), Err)
}

pub(crate) fn track(window: &Rc<WindowHandle>, hwnd: HWND) -> Result<()> {
    apply(hwnd)?;
    if window.get().is_some() {
        WINDOWS.with(|windows| windows.borrow_mut().push(Rc::downgrade(window)));
    }
    Ok(())
}

pub(crate) fn forget_destroyed() {
    WINDOWS.with(|windows| {
        windows
            .borrow_mut()
            .retain(|window| window.upgrade().is_some_and(|owner| owner.get().is_some()));
    });
}

pub(crate) fn apply(hwnd: HWND) -> Result<()> {
    let affinity = if EXCLUDED.get() {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    // SAFETY: The callers supply a live, process-owned top-level window on this UI thread.
    unsafe { SetWindowDisplayAffinity(hwnd, affinity) }
}

#[cfg(test)]
pub(crate) fn read_affinity(hwnd: HWND) -> Result<u32> {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowDisplayAffinity;
    let mut affinity = 0;
    // SAFETY: The test supplies its live HWND and a writable DWORD.
    unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) }?;
    Ok(affinity)
}
