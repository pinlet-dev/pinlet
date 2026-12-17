//! GDI polling and single-shot fallback for physical desktop regions.

use std::{mem::size_of, ptr};

use pinlet_core::{geometry::ScreenRect, image::CpuImage};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, E_OUTOFMEMORY},
        Graphics::Gdi::{
            BitBlt, CreateDIBSection, GdiFlush, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT,
            DIB_RGB_COLORS, SRCCOPY,
        },
    },
};

use crate::win_util::raii::{OwnedBitmap, OwnedHdc, SelectedBitmap};

use super::{
    hub::{device_lost, CopyJob, Worker, WorkerConfig},
    make_opaque,
};

pub(super) fn run(worker: &Worker, config: &WorkerConfig) -> Result<()> {
    worker.recovered(config);
    let mut jobs = Vec::new();
    while let Some(plan) = worker.poll_jobs(config, &mut jobs, false) {
        if jobs.is_empty() {
            worker.wait(config, plan);
        } else {
            upload_jobs(worker, config, &mut jobs)?;
        }
    }
    Ok(())
}

pub(super) fn refresh_static(
    worker: &Worker,
    config: &WorkerConfig,
    jobs: &mut Vec<CopyJob>,
) -> Result<()> {
    worker.poll_jobs(config, jobs, true);
    upload_jobs(worker, config, jobs)
}

fn upload_jobs(worker: &Worker, config: &WorkerConfig, jobs: &mut Vec<CopyJob>) -> Result<()> {
    for mut job in jobs.drain(..) {
        let result = capture(job.source_rect).and_then(|mut image| {
            make_opaque(&mut image);
            job.write(|texture| texture.upload(&image))
        });
        match result {
            Ok(()) => worker.copied(config, std::slice::from_ref(&job)),
            Err(error) if device_lost(&config.device, &error) => return Err(error),
            Err(error) => worker.poll_error(config, &job, &error),
        }
    }
    Ok(())
}

pub(super) fn capture(rect: ScreenRect) -> Result<CpuImage> {
    let width = i32::try_from(rect.w).ok().filter(|&w| w > 0);
    let height = i32::try_from(rect.h).ok().filter(|&h| h > 0);
    let (Some(width), Some(height)) = (width, height) else {
        return Err(Error::new(E_INVALIDARG, "Invalid GDI capture dimensions"));
    };
    let mut image = CpuImage::new_zeroed(rect.size());
    if image.size != rect.size() {
        return Err(Error::new(
            E_OUTOFMEMORY,
            "Could not allocate the GDI image",
        ));
    }

    let screen = OwnedHdc::screen()?;
    let mut memory = OwnedHdc::compatible(Some(&screen))?;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = ptr::null_mut();
    // SAFETY: BI_RGB at 32 bits needs no palette. The info and bits output are valid,
    // and no section handle is supplied, so the new bitmap owns its pixel storage.
    let mut bitmap = unsafe {
        let raw = CreateDIBSection(
            Some(screen.as_raw()),
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        )?;
        OwnedBitmap::from_raw(raw)
    };
    if bits.is_null() {
        return Err(Error::new(
            E_FAIL,
            "CreateDIBSection returned no pixel storage",
        ));
    }
    let selected = SelectedBitmap::new(&mut memory, &mut bitmap)?;
    let bits = bits.cast::<u8>();
    let len = image.data.len();
    // SAFETY: The top-down DIB has exactly width * 4 bytes per row. It is newly
    // allocated and this thread owns both DCs. Initialize even the unused high byte.
    unsafe { bits.write_bytes(0, len) };
    // SAFETY: The selected bitmap covers the destination; the live screen DC accepts
    // signed virtual-desktop source coordinates. GdiFlush synchronizes the DIB writes.
    unsafe {
        BitBlt(
            selected.dc(),
            0,
            0,
            width,
            height,
            Some(screen.as_raw()),
            rect.x,
            rect.y,
            SRCCOPY | CAPTUREBLT,
        )?;
        if !GdiFlush().as_bool() {
            return Err(Error::new(E_FAIL, "GdiFlush failed after BitBlt"));
        }
        ptr::copy_nonoverlapping(bits, image.data.as_mut_ptr(), len);
    }
    Ok(image)
}
