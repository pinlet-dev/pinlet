use std::{num::NonZeroUsize, sync::Mutex};

use pinlet_platform::UiWaker;
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::PostMessageW,
};

use super::hidden_window::WM_APP_WAKE;

pub(crate) struct WindowWaker(Mutex<Option<NonZeroUsize>>);

impl WindowWaker {
    pub(crate) fn new(window: HWND) -> Self {
        Self(Mutex::new(NonZeroUsize::new(window.0 as usize)))
    }

    pub(crate) fn disconnect(&self) {
        *self.0.lock().unwrap_or_else(|error| error.into_inner()) = None;
    }

    pub(super) fn with_window_on_panic(&self, use_window: impl FnOnce(HWND)) {
        if let Ok(window) = self.0.try_lock() {
            if let Some(address) = *window {
                use_window(HWND(address.get() as *mut _));
            }
        }
    }

    pub(crate) fn post(&self, message: u32, wparam: WPARAM) -> bool {
        let window = self.0.lock().unwrap_or_else(|error| error.into_inner());
        window.is_some_and(|address| {
            // SAFETY: Disconnect and destruction are ordered against this lock. The
            // user message carries only an integer ID, never a pointer to Rust data.
            unsafe {
                PostMessageW(
                    Some(HWND(address.get() as *mut _)),
                    message,
                    wparam,
                    LPARAM(0),
                )
            }
            .is_ok()
        })
    }
}

impl UiWaker for WindowWaker {
    fn wake(&self) {
        self.post(WM_APP_WAKE, WPARAM(0));
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, thread};

    use super::*;
    use crate::win_util::wndclass::{WindowClass, WindowOptions, WindowProcedure};
    use pinlet_core::geometry::ScreenRect;
    use windows::Win32::{
        Foundation::LRESULT,
        UI::WindowsAndMessaging::{
            PeekMessageW, HWND_MESSAGE, MSG, PM_REMOVE, WINDOW_EX_STYLE, WNDCLASS_STYLES, WS_POPUP,
        },
    };

    struct Probe;

    impl WindowProcedure for Probe {
        fn message(&mut self, _: HWND, _: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
            None
        }
    }

    #[test]
    fn worker_posts_one_wake_and_disconnected_waker_posts_nothing() {
        static CLASS: WindowClass = WindowClass::new("Pinlet.Waker.Test", WNDCLASS_STYLES(0));
        let window = CLASS
            .create(
                WindowOptions {
                    title: "",
                    frame: ScreenRect::default(),
                    style: WS_POPUP,
                    extended_style: WINDOW_EX_STYLE(0),
                    owner: Some(HWND_MESSAGE),
                },
                Probe,
            )
            .unwrap();
        let waker: Arc<WindowWaker> = Arc::new(WindowWaker::new(window.as_raw().unwrap()));
        let peek = || {
            let mut msg = MSG::default();
            // SAFETY: The test owns this window and writable MSG on the calling thread.
            unsafe {
                PeekMessageW(
                    &mut msg,
                    window.as_raw(),
                    WM_APP_WAKE,
                    WM_APP_WAKE,
                    PM_REMOVE,
                )
            }
            .as_bool()
        };
        let producer = Arc::clone(&waker);
        thread::spawn(move || producer.wake()).join().unwrap();
        assert!(peek());
        waker.disconnect();
        waker.wake();
        assert!(!peek());
    }
}
