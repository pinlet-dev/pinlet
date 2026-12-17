//! Background offline Windows WinRT OCR worker (`Windows.Media.Ocr`).
//!
//! Runs exclusively on a dedicated MTA background thread and silently degrades if the host OS
//! has no OCR language packs installed or recognition fails for any monitor.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
};

use crossbeam_channel::{bounded, Receiver};
use pinlet_core::{
    geometry::ScreenRect,
    image::CpuImage,
    ocr::{OcrLineBox, OcrWordBox},
};
use pinlet_platform::UiWaker;
use windows::{
    core::{Interface, Result},
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapBufferAccessMode, BitmapPixelFormat, SoftwareBitmap,
    },
    Media::Ocr::OcrEngine,
    Win32::System::WinRT::{
        IMemoryBufferByteAccess, RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
    },
};

use crate::runtime::waker::WindowWaker;

/// Handle to an asynchronous background desktop OCR job.
///
/// Dropping the handle signals cancellation so the worker exits early without wasting CPU.
pub(crate) struct OcrTask {
    rx: Receiver<Vec<OcrLineBox>>,
    cancel: Arc<AtomicBool>,
}

impl OcrTask {
    pub(crate) fn spawn(
        desktop_bounds: ScreenRect,
        frames: Vec<(ScreenRect, Arc<CpuImage>)>,
        waker: Option<Arc<WindowWaker>>,
    ) -> Self {
        let (tx, rx) = bounded(1);
        let cancel = Arc::new(AtomicBool::new(false));
        if frames.is_empty() {
            return Self { rx, cancel };
        }
        let worker_cancel = Arc::clone(&cancel);
        let _ = thread::Builder::new()
            .name("pinlet-ocr".into())
            .spawn(move || {
                let lines = run_ocr_worker(desktop_bounds, frames, &worker_cancel);
                if !worker_cancel.load(Ordering::Relaxed) {
                    let _ = tx.try_send(lines);
                    if let Some(waker) = waker {
                        waker.wake();
                    }
                }
            });
        Self { rx, cancel }
    }

    pub(crate) fn try_take(&self) -> Option<Vec<OcrLineBox>> {
        self.rx.try_recv().ok()
    }
}

impl Drop for OcrTask {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Runs offline Windows WinRT OCR synchronously on a cropped BGRA8 image inside a short-lived
/// MTA worker thread (safe to call from an STA UI thread without running a nested message loop).
pub(crate) fn recognize_image_sync(image: &CpuImage) -> Vec<OcrLineBox> {
    if image.size.is_empty() {
        return Vec::new();
    }
    let owned = image.clone();
    thread::Builder::new()
        .name("pinlet-ocr-region".into())
        .spawn(move || {
            let Ok(_guard) = WinRtMtaGuard::enter() else {
                return Vec::new();
            };
            let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() else {
                return Vec::new();
            };
            let max_dim = OcrEngine::MaxImageDimension().unwrap_or(2600).max(64);
            let bounds = ScreenRect::new(0, 0, owned.size.w, owned.size.h);
            recognize_monitor(&engine, max_dim, bounds, bounds, &owned).unwrap_or_default()
        })
        .ok()
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default()
}

struct WinRtMtaGuard;

impl WinRtMtaGuard {
    fn enter() -> Result<Self> {
        // SAFETY: Balances this background thread's MTA initialization in `Drop`.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }?;
        Ok(Self)
    }
}

impl Drop for WinRtMtaGuard {
    fn drop(&mut self) {
        // SAFETY: Matches the successful `RoInitialize` performed on this exact thread.
        unsafe { RoUninitialize() };
    }
}

fn run_ocr_worker(
    desktop_bounds: ScreenRect,
    frames: Vec<(ScreenRect, Arc<CpuImage>)>,
    cancel: &AtomicBool,
) -> Vec<OcrLineBox> {
    let Ok(_guard) = WinRtMtaGuard::enter() else {
        return Vec::new();
    };
    let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() else {
        return Vec::new();
    };
    let max_dim = OcrEngine::MaxImageDimension().unwrap_or(2600).max(64);

    let mut all_lines = Vec::new();
    for (monitor_bounds, image) in frames {
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        if let Ok(mut lines) =
            recognize_monitor(&engine, max_dim, desktop_bounds, monitor_bounds, &image)
        {
            all_lines.append(&mut lines);
        }
    }
    all_lines
}

fn recognize_monitor(
    engine: &OcrEngine,
    max_dim: u32,
    desktop_bounds: ScreenRect,
    monitor_bounds: ScreenRect,
    image: &CpuImage,
) -> Result<Vec<OcrLineBox>> {
    let Some((bitmap, scale_x, scale_y)) = create_software_bitmap(image, max_dim)? else {
        return Ok(Vec::new());
    };
    let operation = engine.RecognizeAsync(&bitmap)?;
    let result = operation.join()?;
    let lines = result.Lines()?;
    let offset_x = (monitor_bounds.x - desktop_bounds.x) as f32;
    let offset_y = (monitor_bounds.y - desktop_bounds.y) as f32;

    let mut out = Vec::new();
    for line in lines {
        let words = line.Words()?;
        let mut word_boxes = Vec::new();
        for word in words {
            let text = word.Text()?.to_string_lossy();
            if text.is_empty() {
                continue;
            }
            let rect = word.BoundingRect()?;
            let width = rect.Width * scale_x;
            let height = rect.Height * scale_y;
            if width > 0.0 && height > 0.0 {
                word_boxes.push(OcrWordBox::new(
                    text,
                    offset_x + rect.X * scale_x,
                    offset_y + rect.Y * scale_y,
                    width,
                    height,
                ));
            }
        }
        if !word_boxes.is_empty() {
            out.push(OcrLineBox::from_words(word_boxes));
        }
    }
    Ok(out)
}

fn create_software_bitmap(
    image: &CpuImage,
    max_dim: u32,
) -> Result<Option<(SoftwareBitmap, f32, f32)>> {
    let src_w = image.size.w;
    let src_h = image.size.h;
    if src_w == 0 || src_h == 0 {
        return Ok(None);
    }
    let min_stride = (src_w as usize).saturating_mul(4);
    if image.stride < min_stride
        || image.data.len() < (src_h as usize - 1).saturating_mul(image.stride) + min_stride
    {
        return Ok(None);
    }

    let (dst_w, dst_h, scale_x, scale_y) = if src_w <= max_dim && src_h <= max_dim {
        (src_w, src_h, 1.0_f32, 1.0_f32)
    } else {
        let ratio = (max_dim as f32 / src_w as f32).min(max_dim as f32 / src_h as f32);
        let w = ((src_w as f32) * ratio).floor().clamp(1.0, max_dim as f32) as u32;
        let h = ((src_h as f32) * ratio).floor().clamp(1.0, max_dim as f32) as u32;
        (w, h, src_w as f32 / w as f32, src_h as f32 / h as f32)
    };

    let bitmap = SoftwareBitmap::CreateWithAlpha(
        BitmapPixelFormat::Bgra8,
        dst_w as i32,
        dst_h as i32,
        BitmapAlphaMode::Ignore,
    )?;

    {
        let buffer = bitmap.LockBuffer(BitmapBufferAccessMode::Write)?;
        let plane = buffer.GetPlaneDescription(0)?;
        let reference = buffer.CreateReference()?;
        let byte_access: IMemoryBufferByteAccess = reference.cast()?;

        let mut ptr = std::ptr::null_mut();
        let mut capacity = 0u32;
        // SAFETY: `byte_access` holds a live write-locked `IMemoryBufferReference` on `bitmap`.
        unsafe { byte_access.GetBuffer(&mut ptr, &mut capacity) }?;
        if ptr.is_null() || plane.StartIndex < 0 || plane.Stride <= 0 {
            return Ok(None);
        }
        let start = plane.StartIndex as usize;
        let dst_stride = plane.Stride as usize;
        let row_bytes = (dst_w as usize).saturating_mul(4);
        let required = start
            .saturating_add((dst_h as usize - 1).saturating_mul(dst_stride))
            .saturating_add(row_bytes);
        if dst_stride < row_bytes || (capacity as usize) < required {
            return Ok(None);
        }
        // SAFETY: `ptr` is non-null, write-locked for the lifetime of `reference`/`buffer`,
        // and `capacity >= required` bytes were verified above.
        let dst = unsafe { std::slice::from_raw_parts_mut(ptr, capacity as usize) };

        if dst_w == src_w && dst_h == src_h {
            for y in 0..dst_h as usize {
                let s0 = y * image.stride;
                let d0 = start + y * dst_stride;
                dst[d0..d0 + row_bytes].copy_from_slice(&image.data[s0..s0 + row_bytes]);
            }
        } else {
            for dy in 0..dst_h as usize {
                let sy = ((dy as f32 + 0.5) * scale_y)
                    .floor()
                    .clamp(0.0, (src_h - 1) as f32) as usize;
                let src_row = sy * image.stride;
                let dst_row = start + dy * dst_stride;
                for dx in 0..dst_w as usize {
                    let sx = ((dx as f32 + 0.5) * scale_x)
                        .floor()
                        .clamp(0.0, (src_w - 1) as f32) as usize;
                    let s = src_row + sx * 4;
                    let d = dst_row + dx * 4;
                    dst[d..d + 4].copy_from_slice(&image.data[s..s + 4]);
                }
            }
        }
    }

    Ok(Some((bitmap, scale_x, scale_y)))
}
