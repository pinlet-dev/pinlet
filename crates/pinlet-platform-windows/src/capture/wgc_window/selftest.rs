//! Standalone calibration against the foreground window.

#[cfg(test)]
mod tests;

use std::{
    thread,
    time::{Duration, Instant},
};

use pinlet_core::geometry::{PhysSize, ScreenRect};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::{ERROR_TIMEOUT, E_INVALIDARG, HWND},
        UI::WindowsAndMessaging::GetForegroundWindow,
    },
};

use super::{frames::try_acquire_frame, pixel_size, NativeCapture};
use crate::{
    capture::window_catalog::{crop_for_window, window_bounds},
    gfx::GfxDevice,
    runtime::dpi::window_dpi,
    system::{
        os_version,
        wgc_access::{self, WinRtScope},
    },
};

/// Runs only when explicitly requested by the diagnostic CLI flag.
pub fn selftest_wgc_calibration() -> std::result::Result<(), String> {
    // SAFETY: The read-only query returns the foreground HWND for the signed-in session.
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return Err("WGC calibration needs a foreground window".into());
    }
    let build = os_version::windows_build().map_err(|e| e.to_string())?;
    let dpi = window_dpi(window).ok_or("The foreground window's DPI is unavailable")?;
    let (visible, outer) = window_bounds(window).map_err(|e| e.to_string())?;
    println!(
        "WGC calibration build={build} dpi={dpi} extended_frame={visible:?} window_rect={outer:?}"
    );
    wgc_access::probe(build)?;
    let measured = measure(window).map_err(|e| e.to_string())?;
    println!(
        "WGC item_size={:?} content_size={:?} visible_crop={:?}",
        measured.item_size, measured.content_size, measured.visible_crop
    );
    Ok(())
}

struct Measurement {
    item_size: PhysSize,
    content_size: PhysSize,
    visible_crop: ScreenRect,
}

fn measure(window: HWND) -> Result<Measurement> {
    let _apartment = WinRtScope::sta()?;
    let gfx = GfxDevice::acquire()?;
    let capture = NativeCapture::open(window, &gfx)?;
    capture.start(|_| {})?;
    let deadline = Instant::now() + Duration::from_secs(2);
    let frame = loop {
        if let Some(frame) = try_acquire_frame(&capture.pool)? {
            break frame;
        }
        if Instant::now() >= deadline {
            return Err(Error::new(
                ERROR_TIMEOUT.to_hresult(),
                "No WGC calibration frame arrived",
            ));
        }
        thread::sleep(Duration::from_millis(10));
    };
    let content_size = pixel_size(frame.0.ContentSize()?)?;
    let (visible, outer) = window_bounds(window)?;
    let visible_crop = crop_for_window(visible, outer, content_size, visible);
    if visible_crop.is_empty() {
        return Err(Error::new(E_INVALIDARG, format!(
            "Ambiguous WGC calibration: content={content_size:?}, extended={visible:?}, outer={outer:?}"
        )));
    }
    Ok(Measurement {
        item_size: capture.size,
        content_size,
        visible_crop,
    })
}
