use std::mem::size_of_val;

use windows::{
    core::{Result, BOOL, HRESULT},
    Win32::{
        Foundation::{COLORREF, HWND},
        Graphics::Dwm::{
            DwmIsCompositionEnabled, DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
            DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_SYSTEMBACKDROP_TYPE,
            DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
        },
    },
};

use pinlet_platform::PlatformCapabilities;

// SDK MARGINS. The direct import keeps the workspace's Windows feature allow-list intact.
#[repr(C)]
struct Margins {
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmExtendFrameIntoClientArea(hwnd: HWND, margins: *const Margins) -> HRESULT;
}

pub(crate) fn supports_acrylic(build: u32) -> bool {
    if build < 22_621 {
        return false;
    }
    // SAFETY: This is a read-only DWM query without caller-owned pointers.
    unsafe { DwmIsCompositionEnabled() }.is_ok_and(|enabled| enabled.as_bool())
}

pub(crate) fn set_dark(hwnd: HWND, build: u32, dark: bool) {
    if build >= 22_000 {
        let dark = BOOL::from(dark);
        // SAFETY: This attribute consumes a Win32 BOOL for the live settings HWND.
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast(),
                size_of_val(&dark) as u32,
            )
        };
    }
}

/// Sets window chrome and returns whether DWM accepted the acrylic material.
pub(crate) fn apply(hwnd: HWND, caps: &PlatformCapabilities, dark: bool) -> bool {
    set_dark(hwnd, caps.os_build, dark);
    if caps.rounded_window_corners {
        let round = DWMWCP_ROUND;
        let border = COLORREF(DWMWA_COLOR_NONE);
        // SAFETY: Both attributes copy the typed values for the live settings HWND.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const round).cast(),
                size_of_val(&round) as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&raw const border).cast(),
                size_of_val(&border) as u32,
            );
        }
    }
    if !caps.system_backdrop_blur {
        return false;
    }
    if enable_acrylic(hwnd).is_ok() {
        return true;
    }
    let none = DWMSBT_NONE;
    // SAFETY: This attribute copies the backdrop enum into the live settings HWND.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const none).cast(),
            size_of_val(&none) as u32,
        )
    };
    false
}

fn enable_acrylic(hwnd: HWND) -> Result<()> {
    let margins = Margins {
        left: -1,
        right: -1,
        top: -1,
        bottom: -1,
    };
    let acrylic = DWMSBT_TRANSIENTWINDOW;
    // SAFETY: Both SDK calls copy their initialized inputs for the live top-level HWND.
    unsafe {
        DwmExtendFrameIntoClientArea(hwnd, &margins).ok()?;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const acrylic).cast(),
            size_of_val(&acrylic) as u32,
        )
    }
}
