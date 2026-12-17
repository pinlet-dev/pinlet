use std::mem::size_of;

use pinlet_core::geometry::{MonitorId, MonitorInfo, ScreenRect, VirtualDesktop};
use pinlet_platform::capture::CaptureError;
use windows::{
    core::{BOOL, PCWSTR},
    Win32::{
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::{
            EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, DEVMODEW,
            DM_DISPLAYFREQUENCY, ENUM_CURRENT_SETTINGS, HDC, HMONITOR, MONITORINFOEXW,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::MONITORINFOF_PRIMARY,
        },
    },
};

use crate::{
    runtime::dpi::{dpi_scale, is_thread_per_monitor_v2},
    win_util::wstr::from_wide_nul,
};

/// Takes a desktop snapshot on the Per-Monitor V2 UI thread after process DPI setup.
pub fn enumerate_monitors() -> Result<VirtualDesktop, CaptureError> {
    if !is_thread_per_monitor_v2() {
        return Err(CaptureError::Platform(
            "Monitor enumeration requires a Per-Monitor V2 thread for physical coordinates".into(),
        ));
    }

    let mut handles = Vec::<HMONITOR>::new();
    // SAFETY: EnumDisplayMonitors invokes the callback synchronously. The vector is
    // writable for the duration of enumeration and is accessed only by the callback then.
    let enumerated = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect_monitor),
            LPARAM(&raw mut handles as isize),
        )
    };
    if !enumerated.as_bool() {
        return Err(CaptureError::Platform("EnumDisplayMonitors failed".into()));
    }

    let mut monitors = Vec::with_capacity(handles.len());
    for handle in handles {
        if let Some(monitor) = read_monitor(handle)? {
            monitors.push(monitor);
        }
    }
    sort_monitors(&mut monitors);
    Ok(VirtualDesktop { monitors })
}

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    // SAFETY: enumerate_monitors passes this exclusively borrowed vector as callback context.
    let handles = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
    handles.push(monitor);
    BOOL(1)
}

fn read_monitor(handle: HMONITOR) -> Result<Option<MonitorInfo>, CaptureError> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let id = monitor_id(handle);
    // SAFETY: MONITORINFOEXW starts with a MONITORINFO and cbSize names the entire writable buffer.
    let found = unsafe { GetMonitorInfoW(handle, (&raw mut info).cast()) };
    if !found.as_bool() {
        return Err(CaptureError::Platform(format!(
            "GetMonitorInfoW failed for monitor {:#x}",
            id.0
        )));
    }

    let name = from_wide_nul(&info.szDevice);
    let bounds = screen_rect(info.monitorInfo.rcMonitor)
        .ok_or_else(|| CaptureError::Platform(format!("Invalid monitor bounds for {name}")))?;
    if bounds.is_empty() {
        return Ok(None);
    }
    let work_area = screen_rect(info.monitorInfo.rcWork)
        .ok_or_else(|| CaptureError::Platform(format!("Invalid monitor work area for {name}")))?;

    let mut dpi = 0;
    let mut dpi_y = 0;
    // SAFETY: Both output variables are writable and handle came from EnumDisplayMonitors.
    unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) }.map_err(
        |error| CaptureError::Platform(format!("GetDpiForMonitor failed for {name}: {error}")),
    )?;
    if dpi == 0 {
        return Err(CaptureError::Platform(format!(
            "GetDpiForMonitor returned zero DPI for {name}"
        )));
    }

    Ok(Some(MonitorInfo {
        id,
        name,
        bounds,
        work_area,
        dpi,
        scale: dpi_scale(dpi),
        is_primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        refresh_hz: refresh_hz(&info.szDevice),
    }))
}

pub(crate) fn monitor_id(handle: HMONITOR) -> MonitorId {
    MonitorId(handle.0 as usize as u64)
}

pub(crate) fn screen_rect(rect: RECT) -> Option<ScreenRect> {
    let width = u32::try_from(i64::from(rect.right) - i64::from(rect.left)).ok()?;
    let height = u32::try_from(i64::from(rect.bottom) - i64::from(rect.top)).ok()?;
    Some(ScreenRect::new(rect.left, rect.top, width, height))
}

fn refresh_hz(device: &[u16; 32]) -> f32 {
    // Avoid accidentally querying the display for the calling thread if the name is empty.
    if device[0] == 0 || !device.contains(&0) {
        return 0.;
    }
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: The device name is terminated. dmSize identifies the initialized output buffer.
    let found =
        unsafe { EnumDisplaySettingsW(PCWSTR(device.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode) };
    if !found.as_bool() {
        return 0.;
    }
    reported_refresh_hz(&mode)
}

fn reported_refresh_hz(mode: &DEVMODEW) -> f32 {
    if mode.dmFields.contains(DM_DISPLAYFREQUENCY) && mode.dmDisplayFrequency > 1 {
        mode.dmDisplayFrequency as f32
    } else {
        0.
    }
}

fn sort_monitors(monitors: &mut [MonitorInfo]) {
    monitors.sort_by_key(|monitor| (monitor.bounds.y, monitor.bounds.x, monitor.id.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_signed_edges_to_unsigned_spans() {
        let negative = RECT {
            left: -2560,
            top: -900,
            right: 0,
            bottom: 540,
        };
        assert_eq!(
            screen_rect(negative),
            Some(ScreenRect::new(-2560, -900, 2560, 1440))
        );

        let wide = RECT {
            left: i32::MIN,
            right: i32::MAX,
            ..negative
        };
        assert_eq!(screen_rect(wide).unwrap().w, u32::MAX);
        assert!(screen_rect(RECT {
            right: -2561,
            ..negative
        })
        .is_none());
    }

    #[test]
    fn sorts_by_signed_y_then_signed_x_with_a_handle_tiebreaker() {
        fn monitor(id: u64, x: i32, y: i32) -> MonitorInfo {
            let bounds = ScreenRect::new(x, y, 100, 100);
            MonitorInfo {
                id: MonitorId(id),
                name: String::new(),
                bounds,
                work_area: bounds,
                dpi: 96,
                scale: 1.,
                is_primary: id == 1,
                refresh_hz: 0.,
            }
        }

        let mut monitors = [
            monitor(4, -100, 0),
            monitor(1, 0, 0),
            monitor(3, -100, 0),
            monitor(2, 0, -100),
        ];
        sort_monitors(&mut monitors);
        assert_eq!(monitors.map(|monitor| monitor.id.0), [2, 3, 4, 1]);
    }

    #[test]
    fn refresh_rate_requires_an_explicit_driver_value() {
        let mut mode = DEVMODEW {
            dmDisplayFrequency: 144,
            ..Default::default()
        };
        assert_eq!(reported_refresh_hz(&mode), 0.);
        mode.dmFields = DM_DISPLAYFREQUENCY;
        assert_eq!(reported_refresh_hz(&mode), 144.);
        mode.dmDisplayFrequency = 1;
        assert_eq!(reported_refresh_hz(&mode), 0.);
        mode.dmDisplayFrequency = 0;
        assert_eq!(reported_refresh_hz(&mode), 0.);
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn probe_windows_desktop() {
        use crate::{
            runtime::dpi::{enable_per_monitor_v2, window_dpi},
            win_util::wndclass::{WindowClass, WindowOptions, WindowProcedure},
        };
        use windows::Win32::{
            Foundation::{HWND, LRESULT, WPARAM},
            UI::WindowsAndMessaging::{WINDOW_EX_STYLE, WNDCLASS_STYLES, WS_POPUP},
        };

        struct DpiProbe;

        impl WindowProcedure for DpiProbe {
            fn message(&mut self, _: HWND, _: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
                None
            }
        }

        static PROBE_CLASS: WindowClass = WindowClass::new("Pinlet.Dpi.Test", WNDCLASS_STYLES(0));
        enable_per_monitor_v2().unwrap();
        enable_per_monitor_v2().unwrap();
        assert!(is_thread_per_monitor_v2());
        let desktop = enumerate_monitors().unwrap();
        assert!(desktop.primary().is_some());
        for monitor in desktop.monitors {
            let origin = monitor.bounds.center();
            let probe = PROBE_CLASS
                .create(
                    WindowOptions {
                        title: "",
                        frame: ScreenRect::new(origin.x, origin.y, 1, 1),
                        style: WS_POPUP,
                        extended_style: WINDOW_EX_STYLE(0),
                        owner: None,
                    },
                    DpiProbe,
                )
                .unwrap();
            assert_eq!(window_dpi(probe.as_raw().unwrap()), Some(monitor.dpi));
            println!("{monitor:?}");
        }
    }
}
