//! Desktop Duplication, GPU crop copies, and duplication recovery.

use std::{
    mem::size_of,
    time::{Duration, Instant},
};

use pinlet_core::{
    geometry::{MonitorId, MonitorInfo, PhysPoint, ScreenRect},
    image::CpuImage,
};
use windows::{
    core::{Error, Interface, Result},
    Win32::{
        Foundation::{E_OUTOFMEMORY, E_UNEXPECTED, RECT},
        Graphics::{
            Direct3D11::{ID3D11Texture2D, D3D11_TEXTURE2D_DESC},
            Dxgi::{
                Common::{
                    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_IDENTITY,
                },
                IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource, DXGI_ERROR_ACCESS_LOST,
                DXGI_ERROR_MORE_DATA, DXGI_ERROR_NOT_FOUND, DXGI_ERROR_UNSUPPORTED,
                DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTDUPL_MOVE_RECT,
            },
        },
    },
};

use crate::{
    gfx::{read_bgra_texture, GfxDevice},
    monitors::{monitor_id, screen_rect},
};

use super::{
    gdi_poll,
    hub::{access_lost, device_lost, CopyJob, Worker, WorkerConfig},
};

const FRAME_WAIT_MS: u32 = 100;
const MAX_LIVE_WAIT: Duration = Duration::from_secs(1);

pub(super) fn run(worker: &Worker, config: &WorkerConfig) -> Result<()> {
    let mut had_duplication = false;
    let mut backoff = RetryBackoff::default();
    while worker.wait_for_subscribers(config) {
        let error = match open_duplication(&config.device, worker.monitor(), config.bounds) {
            Ok(Some(duplication)) => {
                had_duplication = true;
                backoff = RetryBackoff::default();
                worker.recovered(config);
                match pump(worker, config, &duplication) {
                    Ok(()) => return Ok(()),
                    Err(error) => error,
                }
            }
            Ok(None) => return gdi_poll::run(worker, config),
            Err(error) if device_lost(&config.device, &error) => return Err(error),
            Err(error)
                if error.code() == DXGI_ERROR_UNSUPPORTED
                    || (!had_duplication && !access_lost(&error)) =>
            {
                eprintln!(
                    "Pinlet monitor {:?} is using GDI polling: {error}",
                    worker.monitor()
                );
                return gdi_poll::run(worker, config);
            }
            Err(error) => error,
        };
        if device_lost(&config.device, &error) {
            return Err(error);
        }
        worker.recovering(config, &error);
        worker.wait_until(config, Instant::now() + backoff.next_delay());
    }
    Ok(())
}

#[derive(Default)]
struct RetryBackoff(u32);

impl RetryBackoff {
    fn next_delay(&mut self) -> Duration {
        self.0 = (self.0 * 2).clamp(250, 2_000);
        Duration::from_millis(u64::from(self.0))
    }
}

fn pump(
    worker: &Worker,
    config: &WorkerConfig,
    duplication: &IDXGIOutputDuplication,
) -> Result<()> {
    let mut metadata = FrameMetadata::default();
    let mut jobs = Vec::new();
    let mut last_desktop = Instant::now();
    while let Some((capture, plan)) = worker.dxgi_wait(config) {
        if !capture {
            worker.wait(config, plan);
            continue;
        }
        let wait = plan.delay.unwrap_or(MAX_LIVE_WAIT).min(MAX_LIVE_WAIT);
        let wait_ms = wait.as_nanos().div_ceil(1_000_000).max(1) as u32;
        match AcquiredFrame::acquire(duplication, wait_ms) {
            Ok(frame) if frame.desktop_updated() => {
                let copy = copy_frame(worker, config, &frame, &mut metadata, &mut jobs);
                let release = frame.release();
                copy?;
                release?;
                #[cfg(test)]
                worker.count_dxgi_copies(&jobs);
                worker.copied(config, &jobs);
                jobs.clear();
                last_desktop = Instant::now();
            }
            // A pointer-only update does not initialize the desktop image after reopening.
            Ok(frame) => frame.release()?,
            Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => {}
            Err(error) => return Err(error),
        }
        if last_desktop.elapsed() >= MAX_LIVE_WAIT {
            // Fulfil an initial or manual crop on a static desktop, even if the
            // pointer keeps generating messages before AcquireNextFrame times out.
            gdi_poll::refresh_static(worker, config, &mut jobs)?;
            last_desktop = Instant::now();
        }
        // The next iteration delivers any trailing notice, including after a timeout.
    }
    Ok(())
}

fn copy_frame(
    worker: &Worker,
    config: &WorkerConfig,
    frame: &AcquiredFrame<'_>,
    metadata: &mut FrameMetadata,
    jobs: &mut Vec<CopyJob>,
) -> Result<()> {
    metadata.read(frame)?;
    worker.dxgi_jobs(config, jobs, |rect| metadata.affects(rect));
    if jobs.is_empty() {
        return Ok(());
    }
    let texture = frame.texture()?;
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: The DXGI frame keeps this texture alive and the descriptor is writable.
    unsafe { texture.GetDesc(&mut desc) };
    if desc.Width != config.bounds.w
        || desc.Height != config.bounds.h
        || desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
        || desc.MipLevels != 1
        || desc.ArraySize != 1
        || desc.SampleDesc.Count != 1
        || desc.SampleDesc.Quality != 0
    {
        return Err(Error::new(
            DXGI_ERROR_ACCESS_LOST,
            "The desktop surface changed",
        ));
    }
    for job in jobs {
        let rect = job.source_rect;
        job.write(|target| {
            // SAFETY: The duplication and target textures share the worker's current device.
            // The source descriptor matches the monitor, and the frame is still acquired.
            unsafe { target.copy_capture_region(&texture, config.bounds.size(), rect) }
        })?;
    }
    Ok(())
}

#[derive(Default)]
struct FrameMetadata {
    moves: Vec<DXGI_OUTDUPL_MOVE_RECT>,
    dirty: Vec<RECT>,
    move_count: usize,
    dirty_count: usize,
    entire_frame: bool,
}

impl FrameMetadata {
    fn read(&mut self, frame: &AcquiredFrame<'_>) -> Result<()> {
        self.move_count = 0;
        self.dirty_count = 0;
        let bytes = frame.info.TotalMetadataBufferSize;
        // Pointer-only frames have no desktop update. If a desktop update has no
        // metadata, the full frame is the only available description of its changes.
        self.entire_frame = bytes == 0 && frame.desktop_updated();
        if bytes == 0 {
            return Ok(());
        }
        self.move_count = read_rects(&mut self.moves, bytes, |len, out, used| {
            // SAFETY: This frame is acquired and the typed destination covers len bytes.
            unsafe { frame.duplication.GetFrameMoveRects(len, out, used) }
        })?;
        self.dirty_count = read_rects(&mut self.dirty, bytes, |len, out, used| {
            // SAFETY: This frame is acquired and the typed destination covers len bytes.
            unsafe { frame.duplication.GetFrameDirtyRects(len, out, used) }
        })?;
        Ok(())
    }

    fn affects(&self, rect: ScreenRect) -> bool {
        let dirty = self.dirty[..self.dirty_count]
            .iter()
            .copied()
            .filter_map(screen_rect);
        let moves = self.moves[..self.move_count].iter().filter_map(|moved| {
            let source = PhysPoint {
                x: moved.SourcePoint.x,
                y: moved.SourcePoint.y,
            };
            Some((source, screen_rect(moved.DestinationRect)?))
        });
        self.entire_frame || intersects_changes(rect, dirty, moves)
    }
}

pub(super) fn intersects_changes(
    rect: ScreenRect,
    mut dirty: impl Iterator<Item = ScreenRect>,
    mut moves: impl Iterator<Item = (PhysPoint, ScreenRect)>,
) -> bool {
    dirty.any(|region| rect.intersect(&region).is_some())
        || moves.any(|(source, destination)| {
            let from = ScreenRect::new(source.x, source.y, destination.w, destination.h);
            rect.intersect(&destination).is_some() || rect.intersect(&from).is_some()
        })
}

fn read_rects<T: Clone + Default>(
    buffer: &mut Vec<T>,
    mut bytes: u32,
    mut read: impl FnMut(u32, *mut T, &mut u32) -> Result<()>,
) -> Result<usize> {
    let elem_size = size_of::<T>();
    loop {
        let slots = (bytes as usize / elem_size).max(1);
        if slots > buffer.len() {
            buffer
                .try_reserve_exact(slots - buffer.len())
                .map_err(|_| Error::new(E_OUTOFMEMORY, "Allocating DXGI frame metadata"))?;
            buffer.resize(slots, T::default());
        }
        let capacity = (buffer.len() * elem_size) as u32;
        let mut used = 0;
        match read(capacity, buffer.as_mut_ptr(), &mut used) {
            Err(error) if error.code() == DXGI_ERROR_MORE_DATA && used > capacity => bytes = used,
            other => {
                other?;
                if used > capacity || !(used as usize).is_multiple_of(elem_size) {
                    return Err(Error::new(
                        E_UNEXPECTED,
                        "Invalid DXGI rectangle buffer size",
                    ));
                }
                return Ok(used as usize / elem_size);
            }
        }
    }
}

pub(super) fn capture(
    device: &GfxDevice,
    monitor: &MonitorInfo,
    rect: ScreenRect,
) -> Result<CpuImage> {
    let duplication = open_duplication(device, monitor.id, monitor.bounds)?
        .ok_or_else(|| Error::new(DXGI_ERROR_UNSUPPORTED, "The output is rotated"))?;
    let region = rect.to_local(monitor.bounds.origin());
    let deadline = Instant::now() + Duration::from_millis(u64::from(FRAME_WAIT_MS));
    let mut wait_ms = FRAME_WAIT_MS;
    loop {
        let frame = AcquiredFrame::acquire(&duplication, wait_ms)?;
        if frame.desktop_updated() {
            let texture = frame.texture()?;
            // SAFETY: The frame guard keeps the initialized desktop texture acquired.
            // The immediate-context lock serializes the copy and mapped readback.
            return unsafe { read_bgra_texture(device, &texture, Some(region)) };
        }
        // Pointer-only updates share the original deadline.
        drop(frame);
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(Error::from_hresult(DXGI_ERROR_WAIT_TIMEOUT));
        }
        wait_ms = remaining.as_millis().max(1) as u32;
    }
}

fn open_duplication(
    device: &GfxDevice,
    monitor: MonitorId,
    bounds: ScreenRect,
) -> Result<Option<IDXGIOutputDuplication>> {
    device.with_resource_lock(|| {
        // SAFETY: The adapter belongs to the live shared DXGI device.
        let adapter = unsafe { device.dxgi_device().GetAdapter() }?;
        for index in 0..u32::MAX {
            // SAFETY: The adapter is live and validates the output index.
            let output = unsafe { adapter.EnumOutputs(index) }?;
            // SAFETY: The live output writes an owned descriptor.
            let desc = unsafe { output.GetDesc() }?;
            if monitor_id(desc.Monitor) != monitor {
                continue;
            }
            if requires_gdi(desc.Rotation) {
                return Ok(None);
            }
            if !desc.AttachedToDesktop.as_bool()
                || screen_rect(desc.DesktopCoordinates) != Some(bounds)
            {
                return Err(Error::new(
                    DXGI_ERROR_ACCESS_LOST,
                    "The output bounds changed",
                ));
            }
            let output: IDXGIOutput1 = output.cast()?;
            // SAFETY: The live D3D11 device was created on this output's adapter.
            let duplication =
                unsafe { output.DuplicateOutput(device.d3d_device()) }.map_err(|error| {
                    Error::new(error.code(), format!("DuplicateOutput failed: {error}"))
                })?;
            // SAFETY: The new duplication interface is live and returns its mode by value.
            let mode = unsafe { duplication.GetDesc() };
            if requires_gdi(mode.Rotation) {
                return Ok(None);
            }
            if mode.ModeDesc.Width != bounds.w || mode.ModeDesc.Height != bounds.h {
                return Err(Error::new(
                    DXGI_ERROR_ACCESS_LOST,
                    "The duplication mode changed",
                ));
            }
            return Ok(Some(duplication));
        }
        Err(Error::from_hresult(DXGI_ERROR_NOT_FOUND))
    })
}

fn requires_gdi(rotation: DXGI_MODE_ROTATION) -> bool {
    // The shared opener refuses unrotated DXGI textures for both live and one-shot capture.
    rotation != DXGI_MODE_ROTATION_IDENTITY
}

struct AcquiredFrame<'a> {
    duplication: &'a IDXGIOutputDuplication,
    resource: Option<IDXGIResource>,
    info: DXGI_OUTDUPL_FRAME_INFO,
    released: bool,
}

impl<'a> AcquiredFrame<'a> {
    fn acquire(duplication: &'a IDXGIOutputDuplication, wait_ms: u32) -> Result<Self> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        // SAFETY: This private duplication has no outstanding frame. Both outputs stay
        // writable for the bounded call, and each success returns a release guard.
        unsafe { duplication.AcquireNextFrame(wait_ms, &mut info, &mut resource) }.map_err(
            |error| Error::new(error.code(), format!("AcquireNextFrame failed: {error}")),
        )?;
        Ok(Self {
            duplication,
            resource,
            info,
            released: false,
        })
    }

    fn desktop_updated(&self) -> bool {
        self.info.LastPresentTime != 0
    }

    fn texture(&self) -> Result<ID3D11Texture2D> {
        self.resource
            .as_ref()
            .ok_or_else(|| Error::new(E_UNEXPECTED, "DXGI returned no desktop texture"))?
            .cast()
    }

    fn release(mut self) -> Result<()> {
        self.release_once()
    }

    fn release_once(&mut self) -> Result<()> {
        if self.released {
            return Ok(());
        }
        self.released = true;
        drop(self.resource.take());
        // SAFETY: This guard owns one successful acquisition and all operations
        // on its resource have finished.
        unsafe { self.duplication.ReleaseFrame() }
    }
}

impl Drop for AcquiredFrame<'_> {
    fn drop(&mut self) {
        let _ = self.release_once();
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270, DXGI_MODE_ROTATION_ROTATE90,
        DXGI_MODE_ROTATION_UNSPECIFIED,
    };

    use super::*;

    #[test]
    fn only_identity_rotation_can_use_desktop_duplication() {
        assert!(!requires_gdi(DXGI_MODE_ROTATION_IDENTITY));
        assert!([
            DXGI_MODE_ROTATION_ROTATE90,
            DXGI_MODE_ROTATION_ROTATE180,
            DXGI_MODE_ROTATION_ROTATE270,
            DXGI_MODE_ROTATION_UNSPECIFIED,
        ]
        .into_iter()
        .all(requires_gdi));
    }

    #[test]
    fn duplication_retry_backoff_caps_at_two_seconds() {
        let mut backoff = RetryBackoff::default();
        assert_eq!(
            std::array::from_fn::<_, 6, _>(|_| backoff.next_delay().as_millis()),
            [250, 500, 1000, 2000, 2000, 2000],
        );
    }
}
