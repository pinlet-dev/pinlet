use std::{
    thread,
    time::{Duration, Instant},
};

use windows::{
    core::{w, Error, Result, PCWSTR},
    Win32::{
        Foundation::{
            GetLastError, SetLastError, ERROR_ALREADY_EXISTS, ERROR_CANNOT_FIND_WND_CLASS,
            ERROR_INVALID_WINDOW_HANDLE, ERROR_SUCCESS, ERROR_TIMEOUT, E_FAIL, LPARAM, WPARAM,
        },
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{FindWindowExW, PostMessageW, HWND_MESSAGE, WM_CLOSE},
    },
};

use crate::win_util::{raii::OwnedHandle, wstr::to_wide_nul};

use super::hidden_window::{HIDDEN_WINDOW_CLASS, WM_APP_SECOND_INSTANCE};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(2);
const RETRY_INTERVAL: Duration = Duration::from_millis(50);

/// Returns the mutex guard for the primary instance. A forwarded launch returns `None`.
/// Keep the guard alive until the primary's message window and runtime have shut down.
pub(crate) fn acquire() -> Result<Option<OwnedHandle>> {
    acquire_for(WM_APP_SECOND_INSTANCE)
}

pub(super) fn request_quit() -> Result<()> {
    drop(acquire_for(WM_CLOSE)?);
    Ok(())
}

fn acquire_for(message: u32) -> Result<Option<OwnedHandle>> {
    let class = to_wide_nul(HIDDEN_WINDOW_CLASS)?;
    acquire_named(
        w!("Local\\Pinlet.SingleInstance"),
        PCWSTR(class.as_ptr()),
        STARTUP_TIMEOUT,
        message,
    )
}

fn acquire_named(
    name: PCWSTR,
    class: PCWSTR,
    timeout: Duration,
    message: u32,
) -> Result<Option<OwnedHandle>> {
    let start = Instant::now();
    loop {
        let (guard, already_exists) = open_mutex(name)?;
        if !already_exists {
            return Ok(Some(guard));
        }

        // The secondary handle must not keep the name alive if the primary exits.
        drop(guard);
        if notify_primary(class, message)? {
            return Ok(None);
        }

        let remaining = timeout.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            return Err(Error::new(
                ERROR_TIMEOUT.to_hresult(),
                "The existing Pinlet instance did not make its message window available",
            ));
        }
        thread::sleep(remaining.min(RETRY_INTERVAL));
    }
}

fn open_mutex(name: PCWSTR) -> Result<(OwnedHandle, bool)> {
    // SAFETY: The name points to a live NUL-terminated string. Null attributes use
    // the default security descriptor and make the handle non-inheritable.
    let (raw, already_exists) = unsafe {
        SetLastError(ERROR_SUCCESS);
        let raw = CreateMutexW(None, false, name)?;
        (raw, GetLastError() == ERROR_ALREADY_EXISTS)
    };
    // SAFETY: CreateMutexW returned a new handle for this caller to close.
    let guard = unsafe { OwnedHandle::from_raw(raw) }
        .ok_or_else(|| Error::new(E_FAIL, "CreateMutexW returned an invalid handle"))?;
    Ok((guard, already_exists))
}

fn notify_primary(class: PCWSTR, message: u32) -> Result<bool> {
    // SAFETY: The class points to a live NUL-terminated string. HWND_MESSAGE
    // restricts the lookup to message-only windows on this desktop.
    let result = unsafe {
        SetLastError(ERROR_SUCCESS);
        FindWindowExW(Some(HWND_MESSAGE), None, class, PCWSTR::null())
    };
    let window = match result {
        Ok(window) => window,
        Err(error)
            if error.code().is_ok()
                || error.code() == ERROR_CANNOT_FIND_WND_CLASS.to_hresult()
                || error.code() == ERROR_INVALID_WINDOW_HANDLE.to_hresult() =>
        {
            return Ok(false);
        }
        Err(error) => return Err(error),
    };

    // SAFETY: User32 validates the window, and this application message has no pointer payload.
    match unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) } {
        Ok(()) => Ok(true),
        Err(error) if error.code() == ERROR_INVALID_WINDOW_HANDLE.to_hresult() => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win_util::wndclass::{WindowClass, WindowOptions, WindowProcedure};
    use pinlet_core::geometry::ScreenRect;
    use windows::Win32::{
        Foundation::{HWND, LRESULT},
        UI::WindowsAndMessaging::{
            PeekMessageW, MSG, PM_REMOVE, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASS_STYLES,
        },
    };

    static TEST_CLASS: WindowClass =
        WindowClass::new("Pinlet.SingleInstance.Test", WNDCLASS_STYLES(0));

    struct TestWindow;

    impl WindowProcedure for TestWindow {
        fn message(&mut self, _: HWND, _: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
            None
        }
    }

    fn test_name(case: &str) -> Vec<u16> {
        to_wide_nul(format!(
            "Local\\Pinlet.SingleInstance.Test.{}.{case}",
            std::process::id()
        ))
        .unwrap()
    }

    #[test]
    fn primary_guard_reserves_the_name_until_dropped() {
        let name_utf16 = test_name("guard");
        let name = PCWSTR(name_utf16.as_ptr());
        let class = w!("Pinlet.SingleInstance.Test.Unavailable");

        let primary = acquire_named(name, class, Duration::ZERO, WM_APP_SECOND_INSTANCE)
            .unwrap()
            .unwrap();
        let result = acquire_named(name, class, Duration::ZERO, WM_APP_SECOND_INSTANCE);
        assert!(matches!(result, Err(error) if error.code() == ERROR_TIMEOUT.to_hresult()));
        drop(primary);
        assert!(
            acquire_named(name, class, Duration::ZERO, WM_APP_SECOND_INSTANCE)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn secondary_posts_one_message_to_the_message_only_window() {
        let name_utf16 = test_name("forward");
        let name = PCWSTR(name_utf16.as_ptr());
        let class = w!("Pinlet.SingleInstance.Test");
        let _primary = acquire_named(name, class, Duration::ZERO, WM_APP_SECOND_INSTANCE)
            .unwrap()
            .unwrap();
        let window = TEST_CLASS
            .create(
                WindowOptions {
                    title: "",
                    frame: ScreenRect::default(),
                    style: WINDOW_STYLE(0),
                    extended_style: WINDOW_EX_STYLE(0),
                    owner: Some(HWND_MESSAGE),
                },
                TestWindow,
            )
            .unwrap();

        assert!(
            acquire_named(name, class, Duration::ZERO, WM_APP_SECOND_INSTANCE)
                .unwrap()
                .is_none()
        );

        let mut message = MSG::default();
        // SAFETY: This is the calling thread's live message-only window and MSG is writable.
        let found = unsafe {
            PeekMessageW(
                &mut message,
                window.as_raw(),
                WM_APP_SECOND_INSTANCE,
                WM_APP_SECOND_INSTANCE,
                PM_REMOVE,
            )
        };
        assert!(found.as_bool());
        assert_eq!(message.hwnd, window.as_raw().unwrap());
        assert_eq!(message.message, WM_APP_SECOND_INSTANCE);
        assert_eq!(message.wParam.0, 0);
        assert_eq!(message.lParam.0, 0);
    }
}
