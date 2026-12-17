//! Three-way foreground window probe for `Ctrl+Alt+W`:
//! - Path A: Mainstream browser (Chrome/Edge/Brave/Vivaldi/Arc/Firefox) via UI Automation
//!   (`IUIAutomation::ElementFromHandle`, 20ms budget) with clipboard-preserving `Ctrl+L`+`Ctrl+C`
//!   fallback.
//! - Path B: Desktop blank space, Pinlet itself, or browser internal page (`edge://`, `chrome://`,
//!   `about:`) -> minimal built-in interactive web preview window.
//! - Path C: Any other visible local desktop application -> locked `HWND` read-only `WindowMonitor`.

use std::{mem::size_of, path::Path, sync::mpsc, thread, time::Duration};

use pinlet_core::{
    controller::{ActiveBrowserTarget, ForegroundTarget, WindowMonitorTarget},
    geometry::{MonitorId, PhysPoint, ScreenRect},
    web::{classify_address_bar, AddressBarCandidate, AddressBarMatch, BrowserProfile, WebUrl},
    widget::WindowToken,
};
use windows::{
    core::{Interface, BOOL, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT},
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS},
            Gdi::ClientToScreen,
        },
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_MULTITHREADED,
            },
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
            Variant::VARIANT,
        },
        UI::{
            Accessibility::{
                CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationValuePattern,
                TreeScope_Descendants, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId,
                UIA_EditControlTypeId, UIA_ValuePatternId,
            },
            WindowsAndMessaging::{
                EnumChildWindows, GetClassNameW, GetClientRect, GetForegroundWindow, GetWindowRect,
                GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
            },
        },
    },
};

use crate::{
    browser_probe_clipboard::extract_url_via_clipboard,
    monitors::{enumerate_monitors, screen_rect},
    runtime::dpi::window_dpi,
};

const UIA_BUDGET: Duration = Duration::from_millis(20);

/// Probes the current foreground window and classifies it into one of the 3 mutually exclusive
/// `Ctrl+Alt+W` capture routes.
pub fn probe_foreground_target() -> ForegroundTarget {
    // SAFETY: GetForegroundWindow is a read-only Win32 query on the DPI-aware UI thread.
    let foreground = unsafe { GetForegroundWindow() };
    if foreground.0.is_null() {
        return ForegroundTarget::BuiltInBrowser { initial_url: None };
    }

    let class = window_class(foreground);
    let mut pid = 0_u32;
    // SAFETY: `pid` is a writable u32 out-parameter.
    unsafe { GetWindowThreadProcessId(foreground, Some(&mut pid)) };

    // Path B: Pinlet itself, desktop wallpaper/shell, or taskbar.
    if pid == std::process::id() || is_desktop_or_shell_class(&class) {
        return ForegroundTarget::BuiltInBrowser { initial_url: None };
    }

    let exe = process_exe_name(foreground);
    if let Some(profile) = BrowserProfile::detect(&class, exe.as_deref()) {
        // Mainstream browser: ALWAYS Path A (if external http(s) URL) or Path B (built-in web).
        // Never degrades a browser window into Path C local window capture or screen recording.
        return match probe_browser_url_and_doc(foreground, profile) {
            Some((url, doc_rect)) => {
                if let Some(target) = build_browser_target(foreground, &profile, url, doc_rect) {
                    ForegroundTarget::BrowserWeb(target)
                } else {
                    ForegroundTarget::BuiltInBrowser { initial_url: None }
                }
            }
            None => ForegroundTarget::BuiltInBrowser { initial_url: None },
        };
    }

    // Path C: Non-browser local desktop software -> lock target HWND for read-only WGC monitor.
    match build_local_window_target(foreground) {
        Some(target) => ForegroundTarget::LocalWindow(target),
        None => ForegroundTarget::BuiltInBrowser { initial_url: None },
    }
}

/// Legacy helper returning `Some` only when Path A resolves an active browser tab.
pub fn probe_foreground_browser() -> Option<ActiveBrowserTarget> {
    match probe_foreground_target() {
        ForegroundTarget::BrowserWeb(target) => Some(target),
        ForegroundTarget::BuiltInBrowser { .. } | ForegroundTarget::LocalWindow(_) => None,
    }
}

fn is_desktop_or_shell_class(class: &str) -> bool {
    matches!(
        class,
        "" | "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "Windows.UI.Core.CoreWindow"
            | "MultitaskingViewFrame"
    )
}

enum UiaOutcome {
    External(WebUrl, Option<ScreenRect>),
    InternalPage,
    NotFound,
}

fn probe_browser_url_and_doc(
    foreground: HWND,
    profile: BrowserProfile,
) -> Option<(WebUrl, Option<ScreenRect>)> {
    match probe_uia_within_budget(foreground, profile, UIA_BUDGET) {
        Some(UiaOutcome::External(url, doc_rect)) => Some((url, doc_rect)),
        Some(UiaOutcome::InternalPage) => None,
        Some(UiaOutcome::NotFound) | None => {
            // UIA timed out (>20ms) or did not expose an address bar: use clipboard fallback.
            let url = extract_url_via_clipboard(foreground)?;
            Some((url, None))
        }
    }
}

fn probe_uia_within_budget(
    hwnd: HWND,
    profile: BrowserProfile,
    budget: Duration,
) -> Option<UiaOutcome> {
    let raw_hwnd = hwnd.0 as usize;
    let (tx, rx) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("pinlet-uia-probe".into())
        .spawn(move || {
            let outcome = probe_uia_on_worker(HWND(raw_hwnd as *mut _), &profile);
            let _ = tx.send(outcome);
        });
    if spawned.is_err() {
        return None;
    }
    rx.recv_timeout(budget).ok()
}

fn probe_uia_on_worker(hwnd: HWND, profile: &BrowserProfile) -> UiaOutcome {
    // SAFETY: Initializes an MTA COM apartment strictly for this short-lived worker thread.
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let needs_uninit = hr.is_ok();
    let result = probe_uia_url_and_document(hwnd, profile);
    if needs_uninit {
        // SAFETY: Balanced with the successful `CoInitializeEx` call on this same thread.
        unsafe { CoUninitialize() };
    }
    result
}

fn build_browser_target(
    foreground: HWND,
    profile: &BrowserProfile,
    url: WebUrl,
    doc_rect: Option<ScreenRect>,
) -> Option<ActiveBrowserTarget> {
    let viewport = resolve_viewport(foreground, profile, doc_rect)?;
    if viewport.w < 32 || viewport.h < 32 {
        return None;
    }
    let dpi = window_dpi(foreground).unwrap_or(96);
    let dpr = (dpi as f32 / 96.0).clamp(0.5, 4.0);
    let monitor = resolve_monitor_id(viewport.center()).unwrap_or(MonitorId(1));
    let title = window_title(foreground);
    Some(ActiveBrowserTarget {
        url,
        viewport,
        monitor,
        dpr,
        title,
    })
}

fn build_local_window_target(foreground: HWND) -> Option<WindowMonitorTarget> {
    // SAFETY: Read-only Win32 visibility and minimized checks on the foreground HWND.
    let eligible =
        unsafe { IsWindowVisible(foreground).as_bool() && !IsIconic(foreground).as_bool() };
    if !eligible {
        return None;
    }
    let frame = visible_window_bounds(foreground)?;
    if frame.w < 32 || frame.h < 32 {
        return None;
    }
    let monitor = resolve_monitor_id(frame.center()).unwrap_or(MonitorId(1));
    let title = window_title(foreground);
    Some(WindowMonitorTarget {
        window: WindowToken(foreground.0 as usize as u64),
        frame,
        monitor,
        title,
    })
}

fn visible_window_bounds(hwnd: HWND) -> Option<ScreenRect> {
    let mut extended = RECT::default();
    // SAFETY: DWM writes one RECT into our local stack variable.
    let dwm_ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut extended).cast(),
            size_of::<RECT>() as u32,
        )
    }
    .is_ok();
    if dwm_ok {
        if let Some(rect) = screen_rect(extended).filter(|r| !r.is_empty()) {
            return Some(rect);
        }
    }
    let mut outer = RECT::default();
    // SAFETY: GetWindowRect writes one RECT into our local stack variable.
    unsafe { GetWindowRect(hwnd, &mut outer) }.ok()?;
    screen_rect(outer).filter(|r| !r.is_empty())
}

fn resolve_viewport(
    foreground: HWND,
    profile: &BrowserProfile,
    doc_rect: Option<ScreenRect>,
) -> Option<ScreenRect> {
    if let Some(child_class) = profile.renderer_child_class {
        find_child_renderer_rect(foreground, child_class)
            .or(doc_rect)
            .or_else(|| fallback_client_viewport(foreground))
    } else {
        doc_rect.or_else(|| fallback_client_viewport(foreground))
    }
}

fn probe_uia_url_and_document(hwnd: HWND, profile: &BrowserProfile) -> UiaOutcome {
    // SAFETY: COM is initialized on the calling worker thread.
    let Ok(automation) = (unsafe {
        CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
    }) else {
        return UiaOutcome::NotFound;
    };
    // SAFETY: `hwnd` is a top-level foreground window handle; uses ElementFromHandle directly.
    let Ok(root) = (unsafe { automation.ElementFromHandle(hwnd) }) else {
        return UiaOutcome::NotFound;
    };
    match find_address_bar_url(&automation, &root, profile) {
        AddressBarMatch::External(url) => {
            let doc_rect = find_document_rect(&automation, &root);
            UiaOutcome::External(url, doc_rect)
        }
        AddressBarMatch::InternalPage => UiaOutcome::InternalPage,
        AddressBarMatch::NotFound => UiaOutcome::NotFound,
    }
}

fn find_address_bar_url(
    automation: &IUIAutomation,
    root: &IUIAutomationElement,
    profile: &BrowserProfile,
) -> AddressBarMatch {
    let edit_variant = VARIANT::from(UIA_EditControlTypeId.0);
    // SAFETY: Creates a UIA property condition for Edit controls.
    let Ok(condition) =
        (unsafe { automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &edit_variant) })
    else {
        return AddressBarMatch::NotFound;
    };
    // SAFETY: Searches descendants of the foreground browser window for Edit controls.
    let Ok(edits) = (unsafe { root.FindAll(TreeScope_Descendants, &condition) }) else {
        return AddressBarMatch::NotFound;
    };
    // SAFETY: `Length` reads the element count of the UIA array.
    let Ok(raw_len) = (unsafe { edits.Length() }) else {
        return AddressBarMatch::NotFound;
    };
    let len = raw_len.min(64);
    let mut candidates = Vec::with_capacity(len as usize);
    for index in 0..len {
        // SAFETY: `index` is strictly within `0..len`.
        let Ok(element) = (unsafe { edits.GetElement(index) }) else {
            continue;
        };
        let Some(value) = read_value_pattern(&element) else {
            continue;
        };
        // SAFETY: Reads standard read-only UIA string properties from the live element.
        let (automation_id, class_name, name) = unsafe {
            (
                element
                    .CurrentAutomationId()
                    .map(|b| b.to_string())
                    .unwrap_or_default(),
                element
                    .CurrentClassName()
                    .map(|b| b.to_string())
                    .unwrap_or_default(),
                element
                    .CurrentName()
                    .map(|b| b.to_string())
                    .unwrap_or_default(),
            )
        };
        candidates.push(AddressBarCandidate {
            automation_id,
            class_name,
            name,
            value,
        });
    }
    classify_address_bar(profile, &candidates)
}

fn read_value_pattern(element: &IUIAutomationElement) -> Option<String> {
    // SAFETY: Queries optional ValuePattern on the live UIA element.
    let pattern_obj = unsafe { element.GetCurrentPattern(UIA_ValuePatternId) }.ok()?;
    let pattern: IUIAutomationValuePattern = pattern_obj.cast().ok()?;
    // SAFETY: Reads the current BSTR text value of the address-bar Edit control.
    let bstr = unsafe { pattern.CurrentValue() }.ok()?;
    let text = bstr.to_string();
    (!text.trim().is_empty()).then_some(text)
}

fn find_document_rect(
    automation: &IUIAutomation,
    root: &IUIAutomationElement,
) -> Option<ScreenRect> {
    let doc_variant = VARIANT::from(UIA_DocumentControlTypeId.0);
    // SAFETY: Creates a UIA property condition for Document controls.
    let condition =
        unsafe { automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &doc_variant) }
            .ok()?;
    // SAFETY: Searches descendants of the foreground browser window for Document elements.
    let docs = unsafe { root.FindAll(TreeScope_Descendants, &condition) }.ok()?;
    // SAFETY: `Length` reads the count of matched document elements.
    let len = unsafe { docs.Length() }.ok()?.min(16);

    let mut best: Option<ScreenRect> = None;
    for index in 0..len {
        // SAFETY: `index` is within `0..len`.
        let Ok(element) = (unsafe { docs.GetElement(index) }) else {
            continue;
        };
        // SAFETY: Reads the element's physical screen bounding rectangle (Per-Monitor DPI).
        let Ok(rect) = (unsafe { element.CurrentBoundingRectangle() }) else {
            continue;
        };
        if let Some(candidate) = screen_rect(rect).filter(|r| r.w >= 64 && r.h >= 64) {
            let candidate_area = u64::from(candidate.w) * u64::from(candidate.h);
            let best_area = best.map_or(0, |r| u64::from(r.w) * u64::from(r.h));
            if candidate_area > best_area {
                best = Some(candidate);
            }
        }
    }
    best
}

struct RendererSearch<'a> {
    target_class: &'a str,
    best: Option<ScreenRect>,
}

fn find_child_renderer_rect(foreground: HWND, target_class: &str) -> Option<ScreenRect> {
    let mut state = RendererSearch {
        target_class,
        best: None,
    };
    // SAFETY: Synchronous child window enumeration with a valid pointer to `state`.
    let _ = unsafe {
        EnumChildWindows(
            Some(foreground),
            Some(collect_renderer_rect),
            LPARAM((&mut state as *mut RendererSearch<'_>) as isize),
        )
    };
    state.best
}

unsafe extern "system" fn collect_renderer_rect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` points to the caller's live `RendererSearch` during EnumChildWindows.
    let state = unsafe { &mut *(lparam.0 as *mut RendererSearch<'_>) };
    // SAFETY: IsWindowVisible reads window visibility without mutating state.
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return true.into();
    }
    if window_class(hwnd) != state.target_class {
        return true.into();
    }
    if let Some(rect) = client_screen_rect(hwnd).filter(|r| r.w >= 64 && r.h >= 64) {
        let area = u64::from(rect.w) * u64::from(rect.h);
        let prev = state.best.map_or(0, |r| u64::from(r.w) * u64::from(r.h));
        if area > prev {
            state.best = Some(rect);
        }
    }
    true.into()
}

fn fallback_client_viewport(hwnd: HWND) -> Option<ScreenRect> {
    let client = client_screen_rect(hwnd)?;
    let dpi = window_dpi(hwnd).unwrap_or(96);
    let top_chrome = ((88.0 * dpi as f32) / 96.0).round() as u32;
    let h = client.h.saturating_sub(top_chrome);
    (client.w >= 64 && h >= 64).then(|| {
        ScreenRect::new(
            client.x,
            client.y.saturating_add(top_chrome as i32),
            client.w,
            h,
        )
    })
}

fn client_screen_rect(hwnd: HWND) -> Option<ScreenRect> {
    let mut rect = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: Both output structs are writable and valid for the duration of these Win32 calls.
    unsafe {
        GetClientRect(hwnd, &mut rect).ok()?;
        if !ClientToScreen(hwnd, &mut origin).as_bool() {
            return None;
        }
    }
    let w = u32::try_from(i64::from(rect.right) - i64::from(rect.left)).ok()?;
    let h = u32::try_from(i64::from(rect.bottom) - i64::from(rect.top)).ok()?;
    (w > 0 && h > 0).then(|| ScreenRect::new(origin.x, origin.y, w, h))
}

fn resolve_monitor_id(point: PhysPoint) -> Option<MonitorId> {
    let desktop = enumerate_monitors().ok()?;
    desktop
        .monitor_at(point)
        .or_else(|| desktop.primary())
        .map(|monitor| monitor.id)
}

fn window_class(hwnd: HWND) -> String {
    let mut buffer = [0_u16; 64];
    // SAFETY: `buffer` is writable with advertised capacity.
    let len = unsafe { GetClassNameW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..len.max(0) as usize])
}

fn window_title(hwnd: HWND) -> String {
    let mut buffer = [0_u16; 256];
    // SAFETY: `buffer` is writable with advertised capacity.
    let len = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..len.max(0) as usize])
        .trim()
        .chars()
        .take(128)
        .collect()
}

fn process_exe_name(hwnd: HWND) -> Option<String> {
    let mut pid = 0_u32;
    // SAFETY: `pid` is a writable u32 out-parameter.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    // SAFETY: Opens a limited read-only query handle to inspect the executable basename.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0_u16; 512];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` is writable and `len` carries its capacity.
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .is_ok();
    // SAFETY: Closes the owned process handle returned by OpenProcess.
    let _ = unsafe { CloseHandle(handle) };
    if !ok || len == 0 {
        return None;
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    Path::new(&full)
        .file_name()
        .and_then(|name| name.to_str())
        .map(ToOwned::to_owned)
}

#[cfg(test)]
mod tests {
    use pinlet_core::web::{BrowserKind, BrowserProfile};

    #[test]
    fn detects_mainstream_browsers_and_excludes_electron_desktop_apps() {
        assert_eq!(
            BrowserProfile::detect("Chrome_WidgetWin_1", Some("msedge.exe"))
                .unwrap()
                .kind,
            BrowserKind::Edge
        );
        assert_eq!(
            BrowserProfile::detect("Chrome_WidgetWin_1", Some("chrome.exe"))
                .unwrap()
                .kind,
            BrowserKind::Chrome
        );
        assert_eq!(
            BrowserProfile::detect("Chrome_WidgetWin_1", Some("brave.exe"))
                .unwrap()
                .kind,
            BrowserKind::Brave
        );
        assert_eq!(
            BrowserProfile::detect("Chrome_WidgetWin_1", Some("vivaldi.exe"))
                .unwrap()
                .kind,
            BrowserKind::Vivaldi
        );
        assert_eq!(
            BrowserProfile::detect("Chrome_WidgetWin_1", Some("arc.exe"))
                .unwrap()
                .kind,
            BrowserKind::Arc
        );
        assert_eq!(
            BrowserProfile::detect("MozillaWindowClass", Some("firefox.exe"))
                .unwrap()
                .kind,
            BrowserKind::Firefox
        );
        // Electron / local desktop apps must route to Path C (WindowMonitor), never Path A.
        assert!(BrowserProfile::detect("Chrome_WidgetWin_1", Some("Code.exe")).is_none());
        assert!(BrowserProfile::detect("Chrome_WidgetWin_1", Some("WeChat.exe")).is_none());
        assert!(BrowserProfile::detect("Chrome_WidgetWin_1", Some("Discord.exe")).is_none());
        assert!(BrowserProfile::detect("Notepad", Some("notepad.exe")).is_none());
        assert!(BrowserProfile::detect("CabinetWClass", Some("explorer.exe")).is_none());
    }
}
