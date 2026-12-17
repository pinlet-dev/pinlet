//! Z-ordered candidates for the selection overlay's window hints.

use std::mem::size_of;

use pinlet_core::{
    controller::WindowHint,
    geometry::{PhysSize, ScreenRect},
    widget::WindowToken,
};
use pinlet_platform::CaptureError;
use windows::{
    core::{Error, Result as WinResult, BOOL},
    Win32::{
        Foundation::{E_INVALIDARG, HWND, LPARAM, RECT},
        Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
        UI::WindowsAndMessaging::{
            EnumWindows, GetClassNameW, GetWindowLongW, GetWindowRect, GetWindowTextW,
            GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE, WINDOW_EX_STYLE,
            WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        },
    },
};

use crate::{monitors::screen_rect, win_util::wstr::from_wide_nul};

const TITLE_LIMIT: usize = 128;

/// Translates a physical desktop selection to the WGC texture's pixel origin.
/// An empty crop indicates ambiguous capture dimensions or an out-of-bounds selection.
pub fn crop_for_window(
    extended_frame: ScreenRect,
    window_rect: ScreenRect,
    captured_size: PhysSize,
    selection: ScreenRect,
) -> ScreenRect {
    if selection.is_empty() || !extended_frame.contains_rect(&selection) {
        return ScreenRect::default();
    }
    let capture_bounds = if captured_size == extended_frame.size() {
        extended_frame
    } else if captured_size == window_rect.size() && window_rect.contains_rect(&extended_frame) {
        window_rect
    } else {
        return ScreenRect::default();
    };
    let (Some(x), Some(y)) = (
        selection.x.checked_sub(capture_bounds.x),
        selection.y.checked_sub(capture_bounds.y),
    ) else {
        return ScreenRect::default();
    };
    ScreenRect::new(x, y, selection.w, selection.h)
}

pub(super) fn window_bounds(hwnd: HWND) -> WinResult<(ScreenRect, ScreenRect)> {
    let mut outer = RECT::default();
    // SAFETY: GetWindowRect validates the HWND and writes one RECT to this local buffer.
    unsafe { GetWindowRect(hwnd, &mut outer) }?;
    Ok((extended_bounds(hwnd)?, valid_bounds(outer)?))
}

fn extended_bounds(hwnd: HWND) -> WinResult<ScreenRect> {
    let mut extended = RECT::default();
    // SAFETY: This DWM attribute writes one RECT to the writable output.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut extended).cast(),
            size_of::<RECT>() as u32,
        )
    }?;
    valid_bounds(extended)
}

fn valid_bounds(rect: RECT) -> WinResult<ScreenRect> {
    screen_rect(rect)
        .filter(|rect| !rect.is_empty())
        .ok_or_else(|| Error::new(E_INVALIDARG, "Window bounds are empty or invalid"))
}

/// Snapshots visible foreign top-level windows in EnumWindows' top-to-bottom order.
pub fn snapshot() -> Result<Vec<WindowHint>, CaptureError> {
    let mut catalog = Catalog {
        own_pid: std::process::id(),
        windows: Vec::new(),
    };
    // SAFETY: EnumWindows invokes the callback synchronously. Only the callback uses
    // the writable catalog while enumeration runs.
    unsafe { EnumWindows(Some(collect_window), LPARAM(&raw mut catalog as isize)) }
        .map_err(|error| CaptureError::Platform(format!("EnumWindows failed: {error}")))?;
    Ok(catalog.windows)
}

/// Finds the topmost eligible window whose current title contains the saved hint.
pub fn rebind_by_title(windows: &[WindowHint], title_hint: &str) -> Option<WindowToken> {
    if title_hint.trim().is_empty() {
        return None;
    }
    let hint = title_hint.to_lowercase();
    windows
        .iter()
        .find(|window| window.title.to_lowercase().contains(&hint))
        .map(|window| window.window)
}

struct Catalog {
    own_pid: u32,
    windows: Vec<WindowHint>,
}

unsafe extern "system" fn collect_window(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: snapshot passes its exclusively borrowed catalog as callback context.
    let catalog = unsafe { &mut *(data.0 as *mut Catalog) };
    if let Some(window) = candidate(hwnd, catalog.own_pid) {
        catalog.windows.push(window);
    }
    BOOL(1)
}

fn candidate(hwnd: HWND, own_pid: u32) -> Option<WindowHint> {
    let mut owner = 0;
    // SAFETY: The query APIs accept an HWND from EnumWindows and validate it if it has
    // already closed. The owner PID output is writable, and GWL_EXSTYLE is a 32-bit mask.
    let style = unsafe {
        if !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || GetWindowThreadProcessId(hwnd, Some(&mut owner)) == 0
            || owner == own_pid
        {
            return None;
        }
        WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32)
    };
    if !eligible_style(style) {
        return None;
    }

    let mut class = [0; 256];
    // SAFETY: The class name buffer is writable, and the binding passes its length.
    let class_len = unsafe { GetClassNameW(hwnd, &mut class) };
    if class_len == 0
        || matches!(
            from_wide_nul(&class).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd"
        )
    {
        return None;
    }

    let mut cloaked = 0u32;
    // SAFETY: The DWM attribute writes a DWORD to the local output buffer.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
        .ok()?;
    }
    if cloaked != 0 {
        return None;
    }
    let frame = extended_bounds(hwnd).ok()?;
    let mut title = [0; TITLE_LIMIT * 2 + 1];
    // SAFETY: The buffer is writable and includes space for a terminator. The foreign
    // HWND passed the process filter, so GetWindowTextW reads its window caption.
    unsafe { GetWindowTextW(hwnd, &mut title) };
    Some(WindowHint {
        window: WindowToken(hwnd.0 as usize as u64),
        frame,
        title: limited_title(&title),
    })
}

fn eligible_style(style: WINDOW_EX_STYLE) -> bool {
    !style.contains(WS_EX_TOOLWINDOW) || style.contains(WS_EX_APPWINDOW)
}

fn limited_title(wide: &[u16]) -> String {
    let mut title = from_wide_nul(wide);
    if let Some((end, _)) = title.char_indices().nth(TITLE_LIMIT) {
        title.truncate(end);
    }
    title
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wgc_crop_uses_visible_or_outer_origin_in_physical_pixels() {
        let visible = ScreenRect::new(-807, -542, 800, 540);
        let outer = ScreenRect::new(-819, -544, 824, 554);
        let selection = ScreenRect::new(-794, -510, 101, 83);
        assert_eq!(
            crop_for_window(visible, outer, visible.size(), selection),
            ScreenRect::new(13, 32, 101, 83)
        );
        assert_eq!(
            crop_for_window(visible, outer, outer.size(), selection),
            ScreenRect::new(25, 34, 101, 83)
        );
    }

    #[test]
    fn wgc_crop_rejects_unrelated_sizes_and_invalid_selections() {
        let visible = ScreenRect::new(0, 0, 800, 540);
        let outer = ScreenRect::new(-8, 0, 816, 548);
        assert!(crop_for_window(visible, outer, PhysSize::new(801, 540), visible).is_empty());
        let outside_visible = ScreenRect::new(-2, 10, 30, 20);
        assert!(crop_for_window(visible, outer, outer.size(), outside_visible).is_empty());
        assert!(crop_for_window(visible, outer, outer.size(), ScreenRect::default()).is_empty());
    }

    #[test]
    fn appwindow_overrides_toolwindow_exclusion() {
        assert!(eligible_style(WINDOW_EX_STYLE::default()));
        assert!(!eligible_style(WS_EX_TOOLWINDOW));
        assert!(eligible_style(WS_EX_TOOLWINDOW | WS_EX_APPWINDOW));
    }

    #[test]
    fn title_limit_keeps_complete_unicode_characters() {
        let expected = "🪟".repeat(TITLE_LIMIT);
        let wide: Vec<_> = format!("{expected}Z\0").encode_utf16().collect();
        assert_eq!(limited_title(&wide), expected);
        assert!(limited_title(&[0]).is_empty());
    }

    #[test]
    fn title_rebind_is_a_nonempty_case_insensitive_substring_in_z_order() {
        let windows = [
            (1, "Other app"),
            (2, "📄 Quarterly ÜBERView - Pinlet"),
            (3, "überview"),
        ]
        .map(|(id, title)| WindowHint {
            window: WindowToken(id),
            frame: ScreenRect::new(-120, 0, 100, 70),
            title: title.into(),
        });
        assert_eq!(rebind_by_title(&windows, "üBERVIEW"), Some(WindowToken(2)));
        for unmatched in ["", "  ", "closed app"] {
            assert_eq!(rebind_by_title(&windows, unmatched), None);
        }
    }
}
