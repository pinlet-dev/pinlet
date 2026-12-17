use std::{
    collections::HashMap,
    mem::size_of,
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::{CloseHandle, HWND},
    System::{Diagnostics::ToolHelp::*, Threading::GetCurrentProcessId},
    UI::WindowsAndMessaging::{
        GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, GA_ROOT,
    },
};

pub(super) const LOSS_DELAY: Duration = Duration::from_millis(150);

#[derive(Default)]
struct ForegroundInfo<'a> {
    this_window: bool,
    other_pinlet_window: bool,
    browser_family: bool,
    class: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
enum Foreground {
    Keep,
    Exit,
}

fn classify_new_foreground(info: ForegroundInfo<'_>) -> Foreground {
    if info.this_window {
        return Foreground::Keep;
    }
    let system_popup = matches!(
        info.class,
        "IME"
            | "MSCTFIME UI"
            | "CiceroUIWndFrame"
            | "Microsoft.IME.CandidateWindow"
            | "Windows.UI.Core.CoreWindow"
    );
    if (!info.other_pinlet_window && info.browser_family)
        || info.class.starts_with("Chrome_WidgetWin_")
        || system_popup
    {
        Foreground::Keep
    } else {
        Foreground::Exit
    }
}

pub(super) fn confirmed_loss(
    now: Instant,
    deadline: Instant,
    still_external: impl FnOnce() -> bool,
) -> bool {
    now >= deadline && still_external()
}

pub(super) fn deadline(hwnd: HWND, activate_to: HWND, browser_pid: u32) -> Option<Instant> {
    (!keeps_focus(hwnd, activate_to, browser_pid)).then(|| Instant::now() + LOSS_DELAY)
}

pub(super) fn foreground() -> HWND {
    // SAFETY: This is a read-only query performed on the desktop UI thread.
    unsafe { GetForegroundWindow() }
}

pub(super) fn keeps_focus(hwnd: HWND, new: HWND, browser_pid: u32) -> bool {
    if new.is_invalid() {
        return false;
    }
    let mut pid = 0;
    let mut class = [0u16; 160];
    // SAFETY: The handles are queried, and the PID and class buffers are writable.
    let (this_window, other_pinlet_window, class_len) = unsafe {
        GetWindowThreadProcessId(new, Some(&mut pid));
        (
            hwnd == new || GetAncestor(new, GA_ROOT) == hwnd,
            pid == GetCurrentProcessId(),
            GetClassNameW(new, &mut class).max(0) as usize,
        )
    };
    let class = String::from_utf16_lossy(&class[..class_len]);
    let info = ForegroundInfo {
        this_window,
        other_pinlet_window,
        class: &class,
        browser_family: false,
    };
    if classify_new_foreground(info) == Foreground::Keep {
        return true;
    }
    !other_pinlet_window
        && pid != 0
        && browser_pid != 0
        && (pid == browser_pid || is_browser_descendant(pid, browser_pid))
}

fn is_browser_descendant(mut pid: u32, browser: u32) -> bool {
    // SAFETY: The snapshot is a read-only kernel enumeration and is closed after use.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return false;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut parents = HashMap::new();
    // SAFETY: The initialized structure provides the correctly sized enumeration buffer.
    unsafe {
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    for _ in 0..parents.len() {
        if pid == browser {
            return true;
        }
        let Some(&parent) = parents.get(&pid) else {
            break;
        };
        pid = parent;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn af01_browser_pid_and_descendants_keep_focus() {
        assert_eq!(
            classify_new_foreground(ForegroundInfo {
                browser_family: true,
                ..Default::default()
            }),
            Foreground::Keep
        );
    }
    #[test]
    fn af02_chromium_popups_keep_focus() {
        for class in [
            "Chrome_WidgetWin_0",
            "Chrome_WidgetWin_1",
            "Chrome_WidgetWin_2",
        ] {
            assert_eq!(
                classify_new_foreground(ForegroundInfo {
                    class,
                    ..Default::default()
                }),
                Foreground::Keep
            );
        }
    }
    #[test]
    fn af03_ime_and_tsf_windows_keep_focus() {
        for class in [
            "IME",
            "MSCTFIME UI",
            "Windows.UI.Core.CoreWindow",
            "CiceroUIWndFrame",
            "Microsoft.IME.CandidateWindow",
        ] {
            assert_eq!(
                classify_new_foreground(ForegroundInfo {
                    class,
                    ..Default::default()
                }),
                Foreground::Keep
            );
        }
    }
    #[test]
    fn af04_foreign_apps_require_the_full_debounce() {
        let now = Instant::now();
        let foreign = || {
            classify_new_foreground(ForegroundInfo {
                class: "Notepad",
                ..Default::default()
            }) == Foreground::Exit
        };
        let end = now + LOSS_DELAY;
        assert!(!confirmed_loss(now, end, foreign));
        assert!(confirmed_loss(end, end, foreign));
    }
    #[test]
    fn af05_other_pinlet_windows_exit_interactive() {
        assert_eq!(
            classify_new_foreground(ForegroundInfo {
                other_pinlet_window: true,
                ..Default::default()
            }),
            Foreground::Exit
        );
    }
    #[test]
    fn af06_null_and_desktop_can_exit() {
        for class in ["", "Progman", "WorkerW"] {
            assert_eq!(
                classify_new_foreground(ForegroundInfo {
                    class,
                    ..Default::default()
                }),
                Foreground::Exit
            );
        }
    }
    #[test]
    fn af07_shell_tray_can_exit() {
        assert_eq!(
            classify_new_foreground(ForegroundInfo {
                class: "Shell_TrayWnd",
                ..Default::default()
            }),
            Foreground::Exit
        );
    }
    #[test]
    fn af08_return_to_widget_during_debounce_keeps_interactive() {
        let now = Instant::now();
        assert!(!confirmed_loss(now, now, || classify_new_foreground(
            ForegroundInfo {
                this_window: true,
                ..Default::default()
            }
        ) == Foreground::Exit));
    }
}
