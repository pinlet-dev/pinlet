use std::{mem::transmute, sync::OnceLock};

use windows::{
    core::{s, w, Error, Result, BOOL, PCSTR},
    Win32::{
        Foundation::{ERROR_ACCESS_DENIED, HWND},
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
            WindowsAndMessaging::{SM_CXSMICON, SM_CYSMICON, SYSTEM_METRICS_INDEX},
        },
    },
};

const BASE_DPI: u32 = 96;

type Address = unsafe extern "system" fn() -> isize;
type SetProcess = unsafe extern "system" fn(DPI_AWARENESS_CONTEXT) -> BOOL;
type ThreadContext = unsafe extern "system" fn() -> DPI_AWARENESS_CONTEXT;
type ContextsEqual =
    unsafe extern "system" fn(DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT) -> BOOL;
type WindowDpi = unsafe extern "system" fn(HWND) -> u32;
type MetricForDpi = unsafe extern "system" fn(SYSTEM_METRICS_INDEX, u32) -> i32;

struct DpiApis {
    set_process: SetProcess,
    thread_context: ThreadContext,
    contexts_equal: ContextsEqual,
    window_dpi: WindowDpi,
    metric_for_dpi: MetricForDpi,
}

fn apis() -> Result<&'static DpiApis> {
    // Early Windows 10 builds may lack these exports. Load them at runtime so
    // the OS-version check can still display its dialog on those builds.
    static APIS: OnceLock<Result<DpiApis>> = OnceLock::new();
    APIS.get_or_init(|| {
        // SAFETY: User32 is already loaded by the EXE and lives throughout the process.
        let user32 = unsafe { GetModuleHandleW(w!("user32.dll")) }?;
        let address = |name: PCSTR| {
            // SAFETY: The module is live and the name is a static NUL-terminated export name.
            unsafe { GetProcAddress(user32, name) }.ok_or_else(Error::from_thread)
        };
        // SAFETY: These User32 exports have the corresponding signatures in the Windows SDK.
        unsafe {
            Ok(DpiApis {
                set_process: transmute::<Address, SetProcess>(address(s!(
                    "SetProcessDpiAwarenessContext"
                ))?),
                thread_context: transmute::<Address, ThreadContext>(address(s!(
                    "GetThreadDpiAwarenessContext"
                ))?),
                contexts_equal: transmute::<Address, ContextsEqual>(address(s!(
                    "AreDpiAwarenessContextsEqual"
                ))?),
                window_dpi: transmute::<Address, WindowDpi>(address(s!("GetDpiForWindow"))?),
                metric_for_dpi: transmute::<Address, MetricForDpi>(address(s!(
                    "GetSystemMetricsForDpi"
                ))?),
            })
        }
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// Call at startup before creating any windows or querying desktop geometry.
pub fn enable_per_monitor_v2() -> Result<()> {
    let apis = apis()?;
    // SAFETY: This is a predefined awareness context and the API takes no caller-owned memory.
    let result = unsafe { (apis.set_process)(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.ok();
    match result {
        Err(error)
            if error.code() == ERROR_ACCESS_DENIED.to_hresult() && is_thread_per_monitor_v2() =>
        {
            Ok(())
        }
        result => result,
    }
}

pub fn is_thread_per_monitor_v2() -> bool {
    let Ok(apis) = apis() else { return false };
    // SAFETY: Both operands are system DPI contexts. The comparison uses no caller-owned memory.
    unsafe {
        (apis.contexts_equal)(
            (apis.thread_context)(),
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        )
    }
    .as_bool()
}

/// Returns the actual DPI associated with a window, or `None` for an invalid HWND.
pub fn window_dpi(window: HWND) -> Option<u32> {
    let apis = apis().ok()?;
    // SAFETY: The OS validates the window handle and reports an invalid window as zero.
    let dpi = unsafe { (apis.window_dpi)(window) };
    (dpi != 0).then_some(dpi)
}

pub(crate) fn small_icon_size(dpi: u32) -> Result<(i32, i32)> {
    let apis = apis()?;
    // SAFETY: These are valid metric indices and the API has no pointer parameters.
    unsafe {
        Ok((
            (apis.metric_for_dpi)(SM_CXSMICON, dpi),
            (apis.metric_for_dpi)(SM_CYSMICON, dpi),
        ))
    }
}

/// Scale for drawing UI chrome in DIPs. Geometry in the domain model is already in pixels.
pub fn dpi_scale(dpi: u32) -> f32 {
    dpi as f32 / BASE_DPI as f32
}

/// Rounds a nonnegative DIP length to physical pixels for UI chrome.
pub fn dip_to_px(dip: f32, dpi: u32) -> u32 {
    (dip * dpi_scale(dpi)).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_chrome_scaling_preserves_fractional_dpi() {
        assert_eq!(dpi_scale(96), 1.);
        assert_eq!(dpi_scale(120), 1.25);
        assert_eq!(dpi_scale(144), 1.5);
        assert_eq!(dpi_scale(168), 1.75);
        assert_eq!(dip_to_px(6., 120), 8);
        assert_eq!(dip_to_px(14., 168), 25);
        assert_eq!(dip_to_px(0., 168), 0);
    }
}
