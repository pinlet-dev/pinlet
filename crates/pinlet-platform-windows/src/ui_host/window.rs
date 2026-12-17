use std::{rc::Rc, time::Instant};

use pinlet_core::geometry::{MonitorInfo, PhysPoint, PhysSize, ScreenRect, VirtualDesktop};
use windows::{
    core::{Error, Result, PCWSTR},
    Win32::{
        Foundation::{E_FAIL, HWND, POINT, RECT},
        Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST},
        UI::WindowsAndMessaging::{
            GetClientRect, GetCursorPos, SetForegroundWindow, SetWindowTextW, ShowWindow,
            SW_RESTORE, SW_SHOWNORMAL,
        },
    },
};

use crate::{
    gfx::{GfxDevice, WindowSurface},
    monitors::{enumerate_monitors, monitor_id, screen_rect},
    runtime::dpi::{dip_to_px, dpi_scale, window_dpi},
    win_util::{raii::OwnedHwnd, wstr::to_wide_nul},
};

pub(crate) fn set_title(hwnd: HWND, title: &str) -> Result<()> {
    let title = to_wide_nul(title)?;
    // SAFETY: The HWND is owned by this thread and the terminated buffer lives through the call.
    unsafe { SetWindowTextW(hwnd, PCWSTR(title.as_ptr())) }
}

pub(crate) fn cursor_monitor() -> Result<MonitorInfo> {
    let desktop = enumerate_monitors().map_err(|error| Error::new(E_FAIL, error.to_string()))?;
    let mut cursor = POINT::default();
    // SAFETY: The local POINT is writable during this read of the cursor position.
    let point = unsafe { GetCursorPos(&mut cursor) }
        .ok()
        .map(|()| PhysPoint {
            x: cursor.x,
            y: cursor.y,
        });
    point
        .and_then(|point| desktop.monitor_at(point))
        .or_else(|| desktop.primary())
        .or_else(|| desktop.monitors.first())
        .cloned()
        .ok_or_else(|| Error::new(E_FAIL, "No monitor available for Pinlet UI"))
}

pub(super) fn centered(area: ScreenRect, dpi: u32, width: f32, height: f32) -> ScreenRect {
    let width = dip_to_px(width, dpi);
    let height = dip_to_px(height, dpi);
    let center = |origin: i32, extent: u32, side: u32| {
        (i64::from(origin) + (i64::from(extent) - i64::from(side)) / 2)
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    };
    ScreenRect::new(
        center(area.x, area.w, width),
        center(area.y, area.h, height),
        width,
        height,
    )
}

pub(super) fn size(hwnd: HWND) -> Result<PhysSize> {
    let mut rect = RECT::default();
    // SAFETY: The HWND is a live Pinlet window and GetClientRect writes to this local RECT.
    unsafe { GetClientRect(hwnd, &mut rect) }?;
    screen_rect(rect)
        .map(|rect| rect.size())
        .ok_or_else(|| Error::new(E_FAIL, "Invalid Pinlet client rectangle"))
}

pub(super) fn dips(hwnd: HWND) -> Result<((f32, f32), f32)> {
    let scale = dpi_scale(window_dpi(hwnd).ok_or_else(|| Error::new(E_FAIL, "Read client DPI"))?);
    let size = size(hwnd)?;
    Ok(((size.w as f32 / scale, size.h as f32 / scale), scale))
}

pub(super) fn refresh_rate(hwnd: HWND, desktop: &VirtualDesktop) -> Option<f32> {
    // SAFETY: This read-only query uses the live window and retains no references.
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    desktop
        .get(monitor_id(monitor))
        .map(|monitor| monitor.refresh_hz)
}

pub(super) fn create_surface(window: OwnedHwnd) -> Result<WindowSurface> {
    let hwnd = window
        .as_raw()
        .ok_or_else(|| Error::new(E_FAIL, "Pinlet UI HWND was destroyed"))?;
    let size = size(hwnd)?;
    WindowSurface::new(Rc::new(window), GfxDevice::acquire()?, size)
}

pub(super) fn now_ms(now: Instant, start: Instant) -> u32 {
    now.saturating_duration_since(start)
        .as_millis()
        .min(u128::from(u32::MAX)) as u32
}

pub(super) fn show(hwnd: HWND, restore: bool) {
    // SAFETY: Both calls target this UI thread's live popup. The foreground policy is OS-owned.
    unsafe {
        let _ = ShowWindow(hwnd, if restore { SW_RESTORE } else { SW_SHOWNORMAL });
        let _ = SetForegroundWindow(hwnd);
    }
}
