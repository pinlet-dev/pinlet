//! Windows screen capture and the native window catalog.

mod dxgi_dup;
mod gdi_poll;
pub(crate) mod hub;
pub mod notify;
pub(crate) mod wgc_window;
pub mod window_catalog;

pub use wgc_window::selftest_wgc_calibration;

use std::{ffi::OsStr, rc::Rc, sync::Arc};

use pinlet_core::{
    config::CaptureBackendPref,
    geometry::{MonitorId, MonitorInfo, ScreenRect, VirtualDesktop},
    image::CpuImage,
};
use pinlet_platform::{
    CaptureError, CaptureSource, CaptureStream, EventSink, PlatformCapabilities, ScreenCapturer,
    StreamId, StreamRequest,
};

use crate::{
    gfx::{FrameTexture, GfxDevice},
    monitors::enumerate_monitors,
    system::wgc_access::WinRtScope,
};

use self::{hub::CaptureHub, wgc_window::WindowCaptures};

/// Captures physical desktop pixels on the Per-Monitor V2 UI thread.
pub struct WindowsCapturer {
    capabilities: PlatformCapabilities,
    hub: Arc<CaptureHub>,
    windows: Rc<WindowCaptures>,
    backend: CaptureBackendPref,
    _winrt: Option<WinRtScope>,
}

impl WindowsCapturer {
    pub fn new(capabilities: PlatformCapabilities) -> Self {
        Self::with_hub(
            capabilities,
            CaptureBackendPref::Auto,
            Arc::new(CaptureHub::new(None)),
            Rc::new(WindowCaptures::default()),
            None,
        )
    }

    pub(crate) fn with_hub(
        capabilities: PlatformCapabilities,
        backend: CaptureBackendPref,
        hub: Arc<CaptureHub>,
        windows: Rc<WindowCaptures>,
        winrt: Option<WinRtScope>,
    ) -> Self {
        Self {
            capabilities,
            backend,
            hub,
            windows,
            _winrt: winrt,
        }
    }

    /// Takes a published frame for callers that use the capturer without a WindowsShell.
    pub fn take_frame(&self, id: StreamId) -> Option<Arc<FrameTexture>> {
        self.windows
            .take_frame(id)
            .or_else(|| self.hub.take_frame(id))
    }
}

impl ScreenCapturer for WindowsCapturer {
    fn capabilities(&self) -> PlatformCapabilities {
        PlatformCapabilities {
            window_bound_capture: self.windows.is_permitted(),
            ..self.capabilities.clone()
        }
    }

    fn enumerate_monitors(&self) -> Result<VirtualDesktop, CaptureError> {
        enumerate_monitors()
    }

    fn capture_all_monitors_once(&self) -> Result<Vec<(MonitorId, CpuImage)>, CaptureError> {
        let desktop = self.enumerate_monitors()?;
        if desktop.monitors.is_empty() {
            return Ok(Vec::new());
        }
        let device = capture_device();
        desktop
            .monitors
            .iter()
            .map(|monitor| {
                capture_once(monitor, monitor.bounds, device.as_ref())
                    .map(|image| (monitor.id, image))
            })
            .collect()
    }

    fn capture_region_once(
        &self,
        monitor: MonitorId,
        rect: ScreenRect,
    ) -> Result<CpuImage, CaptureError> {
        let desktop = self.enumerate_monitors()?;
        let monitor = desktop
            .get(monitor)
            .filter(|monitor| !rect.is_empty() && monitor.bounds.contains_rect(&rect))
            .ok_or(CaptureError::InvalidRegion)?;
        capture_once(monitor, rect, capture_device().as_ref())
    }

    fn start_stream(
        &self,
        request: StreamRequest,
        sink: Arc<dyn EventSink>,
    ) -> Result<Box<dyn CaptureStream>, CaptureError> {
        match request.source {
            CaptureSource::Window { .. } => self.windows.subscribe(request, sink),
            CaptureSource::ScreenRegion { .. } => {
                self.hub.subscribe(request, sink, prefers_gdi(self.backend))
            }
        }
    }
}

fn capture_device() -> Option<windows::core::Result<Arc<GfxDevice>>> {
    (!(cfg!(debug_assertions) && force_gdi())).then(GfxDevice::acquire)
}

fn force_gdi() -> bool {
    std::env::var_os("PINLET_FORCE_GDI").as_deref() == Some(OsStr::new("1"))
}

pub(crate) fn prefers_gdi(backend: CaptureBackendPref) -> bool {
    backend == CaptureBackendPref::GdiPolling || force_gdi()
}

/// Captures a single physical screen rectangle via GDI BitBlt (`WDA_EXCLUDEFROMCAPTURE` aware).
pub(crate) fn capture_region_gdi(rect: ScreenRect) -> Result<CpuImage, CaptureError> {
    let mut image = gdi_poll::capture(rect)
        .map_err(|error| CaptureError::Platform(format!("BitBlt capture failed: {error}")))?;
    make_opaque(&mut image);
    Ok(image)
}

fn capture_once(
    monitor: &MonitorInfo,
    rect: ScreenRect,
    device: Option<&windows::core::Result<Arc<GfxDevice>>>,
) -> Result<CpuImage, CaptureError> {
    let duplicated = device
        .map(|device| {
            let device = device.as_ref().map_err(Clone::clone)?;
            dxgi_dup::capture(device, monitor, rect)
        })
        .transpose();
    let mut image = match duplicated {
        Ok(Some(image)) => image,
        other => gdi_poll::capture(rect).map_err(|error| {
            let mut message = format!("BitBlt capture of {} failed: {error}", monitor.name);
            if let Err(dxgi_error) = other {
                message.push_str(&format!("; Desktop Duplication: {dxgi_error}"));
            }
            CaptureError::Platform(message)
        })?,
    };
    make_opaque(&mut image);
    Ok(image)
}

fn make_opaque(image: &mut CpuImage) {
    // A desktop capture is an opaque image. In particular, BI_RGB leaves the high byte unused.
    for pixel in image.data.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
}

#[cfg(test)]
mod tests {
    use pinlet_core::geometry::PhysSize;
    use windows::{core::Error, Win32::Graphics::Dxgi::DXGI_ERROR_WAIT_TIMEOUT};

    use super::*;
    use crate::runtime::dpi::enable_per_monitor_v2;

    #[test]
    #[ignore = "captures pixels and window metadata on the signed-in Windows desktop"]
    fn native_capture_smoke() {
        enable_per_monitor_v2().unwrap();
        if cfg!(debug_assertions) && force_gdi() {
            assert!(capture_device().is_none());
            println!("PINLET_FORCE_GDI=1 bypassed Desktop Duplication");
        }
        let capturer = WindowsCapturer::new(PlatformCapabilities::default());
        let desktop = capturer.enumerate_monitors().unwrap();
        let primary = desktop.primary().expect("the test needs an active desktop");
        let frames = capturer.capture_all_monitors_once().unwrap();
        assert_eq!(frames.len(), desktop.monitors.len());
        for ((id, frame), monitor) in frames.iter().zip(&desktop.monitors) {
            assert_eq!(*id, monitor.id);
            assert_opaque_frame(frame, monitor.bounds.size());
        }
        println!(
            "Captured {} complete monitor frame(s) via the HAL",
            frames.len()
        );

        let crop = sample_region(primary);
        let cropped = capturer.capture_region_once(primary.id, crop).unwrap();
        assert_opaque_frame(&cropped, crop.size());
        assert!(matches!(
            capturer.capture_region_once(primary.id, ScreenRect { w: 0, ..crop }),
            Err(CaptureError::InvalidRegion)
        ));
        assert!(matches!(
            capturer.capture_region_once(
                primary.id,
                ScreenRect {
                    w: primary.bounds.w,
                    ..crop
                }
            ),
            Err(CaptureError::InvalidRegion)
        ));
        let timeout = Err(Error::from_hresult(DXGI_ERROR_WAIT_TIMEOUT));
        let fallback = capture_once(primary, crop, Some(&timeout)).unwrap();
        assert_opaque_frame(&fallback, crop.size());
        println!("Region validation and GDI routing after a simulated DXGI timeout passed");

        let windows = window_catalog::snapshot().unwrap();
        assert!(windows.iter().all(|window| {
            window.window.0 != 0 && !window.frame.is_empty() && window.title.chars().count() <= 128
        }));
        println!(
            "Window catalog returned {} eligible candidate(s)",
            windows.len()
        );
    }

    #[test]
    #[ignore = "requires an unrotated primary monitor on the shared D3D11 device's adapter"]
    fn native_dxgi_capture_smoke() {
        enable_per_monitor_v2().unwrap();
        let desktop = enumerate_monitors().unwrap();
        let primary = desktop.primary().expect("the test needs an active desktop");
        let device = GfxDevice::acquire().unwrap();
        let full = dxgi_dup::capture(&device, primary, primary.bounds).unwrap();
        assert_eq!(full.size, primary.bounds.size());
        assert_eq!(full.data.len(), full.stride * full.size.h as usize);
        let crop = sample_region(primary);
        let cropped = dxgi_dup::capture(&device, primary, crop).unwrap();
        assert_eq!(cropped.size, crop.size());
        assert_eq!(cropped.data.len(), cropped.stride * cropped.size.h as usize);
        println!("Desktop Duplication acquired a full frame and a cropped frame");
    }

    fn sample_region(monitor: &MonitorInfo) -> ScreenRect {
        assert!(monitor.bounds.w > 24 && monitor.bounds.h > 16);
        let origin = monitor.bounds.origin();
        ScreenRect::new(origin.x + 7, origin.y + 5, 17, 11)
    }

    fn assert_opaque_frame(image: &CpuImage, size: PhysSize) {
        assert_eq!(image.size, size);
        assert_eq!(image.stride, size.w as usize * 4);
        assert_eq!(image.data.len(), image.stride * size.h as usize);
        assert!(image
            .data
            .iter()
            .skip(3)
            .step_by(4)
            .all(|&alpha| alpha == 255));
    }
}
