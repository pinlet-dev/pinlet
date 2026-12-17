//! Native Win32 manual wheel-driven scrolling screenshot session:
//! click-through selection frame, side real-time long-image preview, floating bottom action bar,
//! low-level wheel hook, and background GDI stitcher worker.

mod action_bar;
mod border;
mod preview;
mod wheel_hook;
mod worker;

use std::sync::Arc;

use pinlet_core::{
    controller::ScrollCaptureOutcome,
    geometry::{MonitorId, MonitorInfo, PhysSize, ScreenRect},
    image::CpuImage,
    scroll_capture::ScrollCaptureAction,
};
use pinlet_platform::OverlayError;
use pinlet_ui::Color;

use crate::{gfx::GfxDevice, runtime::waker::WindowWaker};

use self::{
    action_bar::ScrollActionBar,
    border::{BorderTone, ScrollBorderWindow},
    preview::ScrollPreviewWindow,
    wheel_hook::MouseWheelHook,
    worker::StitchWorker,
};

/// D3D11 Feature Level 11_0 maximum 2D texture dimension when pinning to a GPU widget.
const MAX_PIN_TEXTURE_DIM: u32 = 16_384;

pub(super) struct ScrollCaptureSession {
    monitor: MonitorId,
    border: ScrollBorderWindow,
    preview: ScrollPreviewWindow,
    action_bar: ScrollActionBar,
    wheel_hook: Option<MouseWheelHook>,
    worker: Option<StitchWorker>,
    _gfx: Arc<GfxDevice>,
}

impl ScrollCaptureSession {
    pub(super) fn open(
        monitor: MonitorInfo,
        rect: ScreenRect,
        accent: [u8; 3],
        waker: Option<Arc<WindowWaker>>,
    ) -> Result<Self, OverlayError> {
        if rect.is_empty() {
            return Err(OverlayError::Window(
                "Scroll capture region is empty".to_owned(),
            ));
        }
        let gfx = GfxDevice::acquire().map_err(gpu_error)?;
        let [r, g, b] = accent;
        let accent_color = Color::from_rgb8(r, g, b);

        let border = ScrollBorderWindow::open(rect, monitor.bounds, accent_color, &gfx)
            .map_err(window_error)?;
        let preview =
            ScrollPreviewWindow::open(rect, &monitor, accent_color, &gfx).map_err(window_error)?;
        let action_bar =
            ScrollActionBar::open(rect, &monitor, accent_color, &gfx).map_err(window_error)?;

        // Installing WH_MOUSE_LL enables 80ms post-wheel captures; if unavailable, the worker
        // still captures smoothly via its 120ms periodic interval.
        let wheel_hook = MouseWheelHook::install().ok();
        let (thumb_w, thumb_h) = preview.thumbnail_budget();
        let worker =
            StitchWorker::spawn(rect, thumb_w, thumb_h, waker).map_err(OverlayError::Window)?;

        Ok(Self {
            monitor: monitor.id,
            border,
            preview,
            action_bar,
            wheel_hook,
            worker: Some(worker),
            _gfx: gfx,
        })
    }

    pub(super) fn request_cancel(&self) {
        self.action_bar.request_cancel();
    }

    pub(super) fn poll(&mut self) -> Option<ScrollCaptureAction> {
        if let Some(hook) = self.wheel_hook.as_mut() {
            if hook.take_wheel_event() {
                if let Some(worker) = self.worker.as_ref() {
                    worker.notify_wheel();
                }
            }
        }
        if let Some(update) = self
            .worker
            .as_ref()
            .and_then(StitchWorker::take_latest_update)
        {
            let tone = if update.lost_overlap {
                BorderTone::Warning
            } else if update.max_height_reached {
                BorderTone::Capped
            } else {
                BorderTone::Active
            };
            self.border.set_tone(tone);
            self.preview.apply_update(update);
        }
        self.action_bar.poll_action()
    }

    pub(super) fn finish(mut self, action: ScrollCaptureAction) -> ScrollCaptureOutcome {
        let monitor = self.monitor;
        let worker = self.worker.take();
        // Close all overlay chrome windows and unhook WH_MOUSE_LL immediately.
        drop(self.wheel_hook.take());
        drop(self);

        let Some(worker) = worker else {
            return ScrollCaptureOutcome::Cancelled;
        };
        match action {
            ScrollCaptureAction::Cancel => {
                worker.cancel();
                ScrollCaptureOutcome::Cancelled
            }
            ScrollCaptureAction::Copy => match worker.finish_and_take() {
                Some(image) => ScrollCaptureOutcome::Copy(Box::new(image)),
                None => ScrollCaptureOutcome::Failed(
                    "No frame was captured during scroll screenshot".to_owned(),
                ),
            },
            ScrollCaptureAction::Save => match worker.finish_and_take() {
                Some(image) => ScrollCaptureOutcome::Save(Box::new(image)),
                None => ScrollCaptureOutcome::Failed(
                    "No frame was captured during scroll screenshot".to_owned(),
                ),
            },
            ScrollCaptureAction::Pin => match worker.finish_and_take() {
                Some(image) => {
                    let pinned = clamp_for_gpu_texture(image, MAX_PIN_TEXTURE_DIM);
                    ScrollCaptureOutcome::Pin {
                        monitor,
                        image: Box::new(pinned),
                    }
                }
                None => ScrollCaptureOutcome::Failed(
                    "No frame was captured during scroll screenshot".to_owned(),
                ),
            },
        }
    }
}

/// Ensures an image pinned to a D3D11 widget never exceeds D3D11's max texture dimension.
fn clamp_for_gpu_texture(image: CpuImage, max_dim: u32) -> CpuImage {
    if image.size.w <= max_dim && image.size.h <= max_dim {
        return image;
    }
    let scale = (max_dim as f64 / image.size.w as f64)
        .min(max_dim as f64 / image.size.h as f64)
        .min(1.0);
    let dst_w = ((image.size.w as f64 * scale).round() as u32).clamp(1, max_dim);
    let dst_h = ((image.size.h as f64 * scale).round() as u32).clamp(1, max_dim);
    let src_w = image.size.w as usize;
    let src_h = image.size.h as usize;
    let dst_stride = dst_w as usize * 4;
    let mut data = vec![0u8; dst_stride * dst_h as usize];
    for dy in 0..dst_h as usize {
        let sy = (dy * src_h) / dst_h as usize;
        let src_row = &image.data[sy * image.stride..sy * image.stride + src_w * 4];
        let dst_row = &mut data[dy * dst_stride..(dy + 1) * dst_stride];
        for dx in 0..dst_w as usize {
            let sx = (dx * src_w) / dst_w as usize;
            dst_row[dx * 4..dx * 4 + 4].copy_from_slice(&src_row[sx * 4..sx * 4 + 4]);
        }
    }
    CpuImage {
        size: PhysSize::new(dst_w, dst_h),
        stride: dst_stride,
        data,
    }
}

fn window_error(error: impl std::fmt::Display) -> OverlayError {
    OverlayError::Window(error.to_string())
}

fn gpu_error(error: windows::core::Error) -> OverlayError {
    OverlayError::Gpu(error.to_string())
}
