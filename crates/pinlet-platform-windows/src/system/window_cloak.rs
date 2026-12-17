//! `DWMWA_CLOAK` invisibility for monitored local desktop windows (without minimizing so
//! GPU rendering stays live for WGC), automatic minimize-to-cloak interception, and
//! `EVENT_SYSTEM_FOREGROUND` / `EVENT_SYSTEM_MINIMIZESTART` WinEvent hook management.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    mem::size_of,
    ptr,
    sync::Arc,
    time::{Duration, Instant},
};

use pinlet_core::{controller::AppEvent, widget::WindowToken};
use pinlet_platform::EventSink;
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK},
    UI::{
        Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK},
        WindowsAndMessaging::{
            GetForegroundWindow, GetShellWindow, GetSystemMetrics, GetWindowRect, IsIconic,
            IsWindow, SetForegroundWindow, SetWindowPos, ShowWindow, EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_MINIMIZESTART, HWND_BOTTOM, HWND_TOP, SM_CXVIRTUALSCREEN,
            SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE, SW_SHOWNOACTIVATE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
        },
    },
};

/// Polling cadence for the `IsIconic(hwnd)` fallback when active `WindowMonitor`s exist.
const ICONIC_POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Inclusive WinEvent hook bounds spanning `EVENT_SYSTEM_FOREGROUND` (0x0003) and
/// `EVENT_SYSTEM_MINIMIZESTART` (0x0016). `SetWinEventHook` requires `eventMin <= eventMax`.
const MONITOR_HOOK_EVENT_MIN: u32 = if EVENT_SYSTEM_FOREGROUND < EVENT_SYSTEM_MINIMIZESTART {
    EVENT_SYSTEM_FOREGROUND
} else {
    EVENT_SYSTEM_MINIMIZESTART
};
const MONITOR_HOOK_EVENT_MAX: u32 = if EVENT_SYSTEM_FOREGROUND > EVENT_SYSTEM_MINIMIZESTART {
    EVENT_SYSTEM_FOREGROUND
} else {
    EVENT_SYSTEM_MINIMIZESTART
};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum CloakEntry {
    DwmCloak,
    Offscreen { orig_x: i32, orig_y: i32 },
}

/// Manages cloaked source windows, `IsIconic` fallback polling, and the UI-thread
/// `SetWinEventHook` subscription, restoring all cloaked windows and unhooking on drop.
#[derive(Default)]
pub struct WindowCloakManager {
    entries: HashMap<WindowToken, CloakEntry>,
    monitored: HashSet<WindowToken>,
    hook: Option<WindowMonitorHook>,
    next_iconic_poll: Option<Instant>,
}

impl WindowCloakManager {
    /// Synchronizes the set of actively monitored target windows on the UI thread.
    ///
    /// Installs `SetWinEventHook` when the first live `WindowMonitor` starts and calls
    /// `UnhookWinEvent` immediately once the last `WindowMonitor` closes or freezes.
    pub fn sync_monitored_windows(&mut self, windows: &[WindowToken], sink: &Arc<dyn EventSink>) {
        self.monitored.clear();
        self.monitored.extend(windows.iter().copied());
        MONITORED_WINDOWS.with(|slot| {
            let mut tracked = slot.borrow_mut();
            tracked.clear();
            tracked.extend(windows.iter().copied());
        });

        if self.monitored.is_empty() {
            self.hook = None;
            self.next_iconic_poll = None;
        } else if self.hook.is_none() {
            self.hook = WindowMonitorHook::install(Arc::clone(sink));
        }
    }

    /// Fallback monitor timer: checks `IsIconic(hwnd)` for each actively monitored window
    /// so minimization is still caught if `EVENT_SYSTEM_MINIMIZESTART` was missed.
    pub fn poll_minimized(&mut self, now: Instant) -> (Vec<WindowToken>, Option<Instant>) {
        if self.monitored.is_empty() {
            self.next_iconic_poll = None;
            return (Vec::new(), None);
        }
        if let Some(next) = self.next_iconic_poll {
            if now < next {
                return (Vec::new(), Some(next));
            }
        }
        let next = now + ICONIC_POLL_INTERVAL;
        self.next_iconic_poll = Some(next);

        let mut minimized: Vec<WindowToken> = self
            .monitored
            .iter()
            .copied()
            .filter(|&token| is_window_iconic(token))
            .collect();
        minimized.sort_by_key(|token| token.0);
        (minimized, Some(next))
    }

    /// Intercepts minimization of a monitored window and converts it into visual cloaking:
    /// 1) `ShowWindow(hwnd, SW_SHOWNOACTIVATE)` cancels iconic hibernation so GPU/WGC stays live;
    /// 2) `DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &1i32, ...)` hides it visually (with
    ///    off-screen fallback if the OS refuses cross-process cloaking);
    /// 3) If `GetForegroundWindow() == hwnd`, moves it to `HWND_BOTTOM` and switches foreground
    ///    to `GetShellWindow()` so a later taskbar click reliably fires `EVENT_SYSTEM_FOREGROUND`.
    pub fn intercept_minimize_to_cloak(&mut self, token: WindowToken) -> Result<(), String> {
        let hwnd = to_hwnd(token);
        // SAFETY: Read-only Win32 validation of an opaque window handle.
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            self.entries.remove(&token);
            return Ok(());
        }
        // SAFETY: Restores the live window from iconic state without activating it.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        self.apply_cloak(token, hwnd)?;
        lower_and_yield_foreground(hwnd);
        Ok(())
    }

    /// Applies or removes invisibility on `token` without minimizing it.
    ///
    /// Primary mechanism: `DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, ...)`.
    /// If Windows denies cross-process `DWMWA_CLOAK` (`E_ACCESSDENIED`), falls back to
    /// moving the window outside the virtual desktop while keeping it un-minimized and
    /// live for WGC, restoring its exact original position on uncloak.
    pub fn set_cloaked(&mut self, token: WindowToken, cloaked: bool) -> Result<(), String> {
        let hwnd = to_hwnd(token);
        // SAFETY: Read-only Win32 validation of an opaque window handle.
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            self.entries.remove(&token);
            return Ok(());
        }
        if cloaked {
            if self.entries.contains_key(&token) {
                lower_and_yield_foreground(hwnd);
                return Ok(());
            }
            self.apply_cloak(token, hwnd)?;
            lower_and_yield_foreground(hwnd);
            Ok(())
        } else {
            let entry = self.entries.remove(&token);
            match entry {
                Some(CloakEntry::Offscreen { orig_x, orig_y }) => {
                    clear_dwm_cloak(hwnd);
                    // SAFETY: Restores the live window to its saved desktop coordinates.
                    let _ = unsafe {
                        SetWindowPos(
                            hwnd,
                            Some(HWND_TOP),
                            orig_x,
                            orig_y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOACTIVATE,
                        )
                    };
                    Ok(())
                }
                Some(CloakEntry::DwmCloak) | None => {
                    clear_dwm_cloak(hwnd);
                    // SAFETY: Raises the uncloaked window back out of `HWND_BOTTOM` without
                    // stealing focus if restored via right-click menu or shutdown cleanup.
                    let _ = unsafe {
                        SetWindowPos(
                            hwnd,
                            Some(HWND_TOP),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        )
                    };
                    Ok(())
                }
            }
        }
    }

    /// Restores every tracked cloaked window (e.g. on Pinlet shutdown).
    pub fn uncloak_all(&mut self) {
        let tokens: Vec<WindowToken> = self.entries.keys().copied().collect();
        for token in tokens {
            let _ = self.set_cloaked(token, false);
        }
    }

    /// Restores all cloaked windows and immediately uninstalls the WinEvent hook.
    pub fn shutdown(&mut self) {
        self.uncloak_all();
        self.monitored.clear();
        self.next_iconic_poll = None;
        self.hook = None;
        MONITORED_WINDOWS.with(|slot| slot.borrow_mut().clear());
    }

    fn apply_cloak(&mut self, token: WindowToken, hwnd: HWND) -> Result<(), String> {
        let enable: i32 = 1;
        // SAFETY: Passes a valid initialized 32-bit BOOL (`1i32`) to `DWMWA_CLOAK` for a
        // validated live `HWND`.
        let dwm_result = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_CLOAK,
                ptr::from_ref(&enable).cast(),
                size_of::<i32>() as u32,
            )
        };
        if dwm_result.is_ok() {
            self.entries.insert(token, CloakEntry::DwmCloak);
            return Ok(());
        }

        // Preserve original desktop coordinates if already parked off-screen.
        let (orig_x, orig_y) = match self.entries.get(&token).copied() {
            Some(CloakEntry::Offscreen { orig_x, orig_y }) => (orig_x, orig_y),
            _ => {
                let mut rect = RECT::default();
                // SAFETY: `rect` is writable for this synchronous geometry query on a live HWND.
                unsafe { GetWindowRect(hwnd, &mut rect) }.map_err(|error| {
                    format!("Could not read window bounds before hiding: {error}")
                })?;
                (rect.left, rect.top)
            }
        };
        let (off_x, off_y) = offscreen_parking_point();
        // SAFETY: Repositions the live foreign window without activating or minimizing it.
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                off_x,
                off_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            )
        }
        .map_err(|error| format!("Could not hide monitored source window: {error}"))?;
        self.entries
            .insert(token, CloakEntry::Offscreen { orig_x, orig_y });
        Ok(())
    }
}

impl Drop for WindowCloakManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn to_hwnd(token: WindowToken) -> HWND {
    HWND(token.0 as usize as *mut _)
}

fn is_window_iconic(token: WindowToken) -> bool {
    let hwnd = to_hwnd(token);
    // SAFETY: Read-only Win32 checks on an opaque window handle.
    unsafe { IsWindow(Some(hwnd)).as_bool() && IsIconic(hwnd).as_bool() }
}

fn clear_dwm_cloak(hwnd: HWND) {
    let disable: i32 = 0;
    // SAFETY: Clears `DWMWA_CLOAK` (`0i32`) on a validated live `HWND`.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            ptr::from_ref(&disable).cast(),
            size_of::<i32>() as u32,
        )
    };
}

fn lower_and_yield_foreground(hwnd: HWND) {
    // SAFETY: `GetForegroundWindow` reads the current foreground HWND without side effects.
    if unsafe { GetForegroundWindow() } != hwnd {
        return;
    }
    // SAFETY: Moves the live cloaked window to the bottom of Z-order without activating it.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_BOTTOM),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
    // SAFETY: `GetShellWindow` returns the desktop shell window (or null if unavailable).
    let shell = unsafe { GetShellWindow() };
    if !shell.0.is_null() {
        // SAFETY: Hands foreground focus to the live desktop shell window so a subsequent
        // taskbar click on the cloaked window reliably fires `EVENT_SYSTEM_FOREGROUND`.
        let _ = unsafe { SetForegroundWindow(shell) };
    }
}

fn offscreen_parking_point() -> (i32, i32) {
    // SAFETY: GetSystemMetrics reads virtual-screen extents without side effects.
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    (
        vx.saturating_add(vw).saturating_add(4096),
        vy.saturating_add(vh).saturating_add(4096),
    )
}

thread_local! {
    static MONITOR_EVENT_SINK: RefCell<Option<Arc<dyn EventSink>>> = const { RefCell::new(None) };
    static MONITORED_WINDOWS: RefCell<HashSet<WindowToken>> = RefCell::new(HashSet::new());
}

/// Pure event-routing filter used by the WinEvent callback so unrelated windows incur zero
/// channel traffic or UI-loop wakeups.
fn classify_win_event(
    event: u32,
    token: WindowToken,
    monitored: &HashSet<WindowToken>,
) -> Option<AppEvent> {
    if !monitored.contains(&token) {
        return None;
    }
    match event {
        EVENT_SYSTEM_MINIMIZESTART => Some(AppEvent::WindowMinimizeStarted(token)),
        EVENT_SYSTEM_FOREGROUND => Some(AppEvent::ForegroundWindowChanged(token)),
        _ => None,
    }
}

/// UI-thread RAII subscription to `EVENT_SYSTEM_FOREGROUND` .. `EVENT_SYSTEM_MINIMIZESTART`
/// via `SetWinEventHook`, automatically uninstalled with `UnhookWinEvent` on drop.
struct WindowMonitorHook {
    hook: HWINEVENTHOOK,
}

impl WindowMonitorHook {
    fn install(sink: Arc<dyn EventSink>) -> Option<Self> {
        MONITOR_EVENT_SINK.with(|slot| *slot.borrow_mut() = Some(sink));
        // SAFETY: Out-of-context WinEvent hook runs `monitor_win_event_proc` on this UI
        // message-loop thread; `Drop` calls `UnhookWinEvent` before thread exit.
        let hook = unsafe {
            SetWinEventHook(
                MONITOR_HOOK_EVENT_MIN,
                MONITOR_HOOK_EVENT_MAX,
                None,
                Some(monitor_win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if hook.is_invalid() {
            MONITOR_EVENT_SINK.with(|slot| slot.borrow_mut().take());
            return None;
        }
        Some(Self { hook })
    }
}

impl Drop for WindowMonitorHook {
    fn drop(&mut self) {
        if !self.hook.is_invalid() {
            // SAFETY: `self.hook` was returned by `SetWinEventHook` on this UI thread.
            let _ = unsafe { UnhookWinEvent(self.hook) };
            self.hook = HWINEVENTHOOK::default();
        }
        MONITOR_EVENT_SINK.with(|slot| slot.borrow_mut().take());
    }
}

unsafe extern "system" fn monitor_win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if hwnd.0.is_null() {
        return;
    }
    let token = WindowToken(hwnd.0 as usize as u64);
    let mapped = MONITORED_WINDOWS.with(|slot| classify_win_event(event, token, &slot.borrow()));
    let Some(app_event) = mapped else {
        return;
    };
    MONITOR_EVENT_SINK.with(|slot| {
        if let Some(sink) = slot.borrow().as_ref() {
            sink.send(app_event);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct RecordingSink {
        events: Mutex<Vec<AppEvent>>,
    }

    impl EventSink for RecordingSink {
        fn send(&self, event: AppEvent) {
            self.events.lock().unwrap().push(event);
        }
    }

    #[test]
    fn hook_event_bounds_are_ordered_and_cover_minimize_and_foreground() {
        const {
            assert!(MONITOR_HOOK_EVENT_MIN <= MONITOR_HOOK_EVENT_MAX);
            assert!(EVENT_SYSTEM_FOREGROUND >= MONITOR_HOOK_EVENT_MIN);
            assert!(EVENT_SYSTEM_FOREGROUND <= MONITOR_HOOK_EVENT_MAX);
            assert!(EVENT_SYSTEM_MINIMIZESTART >= MONITOR_HOOK_EVENT_MIN);
            assert!(EVENT_SYSTEM_MINIMIZESTART <= MONITOR_HOOK_EVENT_MAX);
        }
    }

    #[test]
    fn classify_win_event_filters_to_monitored_windows_only() {
        let watched = WindowToken(0x1111);
        let other = WindowToken(0x2222);
        let set = HashSet::from([watched]);

        assert_eq!(
            classify_win_event(EVENT_SYSTEM_MINIMIZESTART, watched, &set),
            Some(AppEvent::WindowMinimizeStarted(watched))
        );
        assert_eq!(
            classify_win_event(EVENT_SYSTEM_FOREGROUND, watched, &set),
            Some(AppEvent::ForegroundWindowChanged(watched))
        );
        assert_eq!(
            classify_win_event(EVENT_SYSTEM_MINIMIZESTART, other, &set),
            None
        );
        assert_eq!(
            classify_win_event(EVENT_SYSTEM_FOREGROUND, other, &set),
            None
        );
        // Unrelated event code inside the hook range is ignored.
        assert_eq!(classify_win_event(0x000A, watched, &set), None);
    }

    #[test]
    fn sync_monitored_windows_installs_and_unhooks_dynamically() {
        let sink: Arc<dyn EventSink> = Arc::new(RecordingSink::default());
        let mut manager = WindowCloakManager::default();
        assert!(manager.hook.is_none());

        let token = WindowToken(0xCAFE);
        manager.sync_monitored_windows(&[token], &sink);
        assert!(manager.hook.is_some());
        assert!(manager.monitored.contains(&token));

        // Removing the last monitor immediately uninstalls the hook (UnhookWinEvent).
        manager.sync_monitored_windows(&[], &sink);
        assert!(manager.hook.is_none());
        assert!(manager.monitored.is_empty());
        assert!(manager.next_iconic_poll.is_none());
    }
}
