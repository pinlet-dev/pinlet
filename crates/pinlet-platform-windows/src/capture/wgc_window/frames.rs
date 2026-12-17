//! The WGC callback's calibrated crop, frame pacing, and window health.

use std::{
    sync::{atomic::AtomicBool, Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use pinlet_core::{
    controller::StreamStatus,
    geometry::{PhysSize, ScreenRect},
    widget::WindowToken,
};
use pinlet_platform::{CaptureError, EventSink, StreamId, StreamRequest, UiWaker};
use windows::{
    core::{AgileReference, Error, Interface, Result},
    Graphics::{
        Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool},
        DirectX::Direct3D11::IDirect3DDevice,
    },
    Win32::{
        Foundation::E_INVALIDARG,
        Graphics::Direct3D11::{ID3D11Texture2D, D3D11_TEXTURE2D_DESC},
        System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess,
        UI::WindowsAndMessaging::{IsIconic, IsWindow},
    },
};

use super::{hwnd, pixel_size, stream_event, NativeCapture, BUFFERS, FORMAT};
use crate::{
    capture::{
        notify::{self, FrameSchedule},
        window_catalog::{crop_for_window, window_bounds},
    },
    gfx::{FrameTexture, GfxDevice},
    runtime::waker::WindowWaker,
};

const HOUSEKEEPING: Duration = Duration::from_millis(500);
const FIRST_FRAME_BUDGET: Duration = Duration::from_secs(2);

pub(super) struct WindowFrames {
    window: WindowToken,
    id: StreamId,
    device: AgileReference<IDirect3DDevice>,
    sink: Arc<dyn EventSink>,
    waker: Option<Arc<WindowWaker>>,
    pending: AtomicBool,
    frames: Mutex<Frames>,
}

struct Frames {
    texture: Arc<FrameTexture>,
    selection: ScreenRect,
    pool_size: PhysSize,
    calibrated: Option<ScreenRect>,
    latest: Option<Sample>,
    schedule: FrameSchedule,
    fps: u8,
    paused: bool,
    minimized: bool,
    ended: bool,
    check_at: Instant,
    first_frame_by: Option<Instant>,
}

impl Frames {
    fn automatic_fps(&self) -> u8 {
        if self.paused || self.minimized {
            0
        } else {
            self.fps
        }
    }
}

/// Holds one of the pool's two frames for a manual refresh of static content.
/// Closing the frame before recreating the pool lets WGC reclaim its buffer.
pub(super) struct AcquiredFrame(pub Direct3D11CaptureFrame);

impl Drop for AcquiredFrame {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}

struct Sample {
    source: ID3D11Texture2D,
    buffer_size: PhysSize,
    crop: ScreenRect,
    _frame: AcquiredFrame,
}

impl WindowFrames {
    pub(super) fn new(
        window: WindowToken,
        crop: ScreenRect,
        request: &StreamRequest,
        sink: Arc<dyn EventSink>,
        waker: Option<Arc<WindowWaker>>,
        gfx: Arc<GfxDevice>,
        native: &NativeCapture,
    ) -> Result<Self> {
        validate_crop(crop)?;
        let now = Instant::now();
        Ok(Self {
            window,
            id: request.id,
            device: native.device.clone(),
            sink,
            waker,
            pending: AtomicBool::default(),
            frames: Mutex::new(Frames {
                texture: Arc::new(FrameTexture::new(gfx, crop.size())?),
                selection: crop,
                pool_size: native.size,
                calibrated: None,
                latest: None,
                schedule: FrameSchedule::default(),
                fps: request.max_fps.min(60),
                paused: false,
                minimized: false,
                ended: false,
                check_at: now,
                first_frame_by: Some(now + FIRST_FRAME_BUDGET),
            }),
        })
    }

    pub(super) fn arrived(&self, pool: &Direct3D11CaptureFramePool) -> Result<()> {
        let mut frames = self.lock();
        if frames.ended {
            return Ok(());
        }
        let Some(frame) = try_acquire_frame(pool)? else {
            return Ok(());
        };
        let window = hwnd(self.window);
        // SAFETY: IsIconic queries the HWND without dereferencing it or borrowing Rust data.
        if unsafe { IsIconic(window).as_bool() } {
            return Ok(());
        }
        let content = frame.0.ContentSize()?;
        if content.Width <= 0 || content.Height <= 0 {
            return Ok(());
        }
        let content_size = pixel_size(content)?;
        let resized = content_size != frames.pool_size;
        if (resized || frames.calibrated.is_none())
            && !self.calibrate_frame(&mut frames, content_size)?
        {
            return Ok(());
        }
        if resized {
            frames.latest = None;
            frames.first_frame_by = Some(Instant::now() + FIRST_FRAME_BUDGET);
        }
        let restored = std::mem::take(&mut frames.minimized);
        self.record_frame(&mut frames, frame, content_size)?;
        if resized {
            // The first resized frame may be the only update for a static window.
            // Publish its valid crop before releasing the old pool's buffers.
            frames.latest = None;
            pool.Recreate(&self.device.resolve()?, FORMAT, BUFFERS, content)?;
            frames.pool_size = content_size;
        }
        drop(frames);
        if restored {
            self.send(StreamStatus::SourceRestored);
        }
        Ok(())
    }

    fn calibrate_frame(&self, frames: &mut Frames, content_size: PhysSize) -> Result<bool> {
        let (visible, outer) = window_bounds(hwnd(self.window))?;
        if content_size != visible.size() && content_size != outer.size() {
            // A queued thumbnail can arrive after IsIconic becomes false. Keep
            // the pool at the last known size until a frame matches the live HWND.
            frames
                .first_frame_by
                .get_or_insert_with(|| Instant::now() + FIRST_FRAME_BUDGET);
            return Ok(false);
        }
        let selection = frames.selection.translate(visible.x, visible.y);
        if !visible.contains_rect(&selection) {
            frames.calibrated = None;
            return Ok(true);
        }
        let crop = crop_for_window(visible, outer, content_size, selection);
        if crop.is_empty() {
            return Err(Error::new(
                E_INVALIDARG,
                "WGC could not calibrate the window crop",
            ));
        }
        frames.calibrated = Some(crop);
        Ok(true)
    }

    fn record_frame(
        &self,
        frames: &mut Frames,
        frame: AcquiredFrame,
        content_size: PhysSize,
    ) -> Result<()> {
        let Some(crop) = frames.calibrated else {
            // Keep the existing crop while the source is smaller than the original selection.
            frames.first_frame_by = None;
            return Ok(());
        };
        let source = frame_texture(&frame.0)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: The live D3D11 texture writes one complete texture descriptor.
        unsafe { source.GetDesc(&mut desc) };
        let buffer_size = PhysSize::new(desc.Width, desc.Height);
        let valid_pixels = ScreenRect::new(
            0,
            0,
            buffer_size.w.min(content_size.w),
            buffer_size.h.min(content_size.h),
        );
        if !valid_pixels.contains_rect(&crop) {
            // A growing window can report dimensions beyond the old pool buffer.
            return Ok(());
        }
        frames.latest = Some(Sample {
            source,
            buffer_size,
            crop,
            _frame: frame,
        });
        frames.first_frame_by = None;
        self.copy_latest(frames)
    }

    pub(super) fn tick(&self, now: Instant) -> Option<Instant> {
        let mut frames = self.lock();
        if frames.ended {
            return None;
        }
        let mut transition = None;
        if now >= frames.check_at {
            frames.check_at = now + HOUSEKEEPING;
            let window = hwnd(self.window);
            // SAFETY: Both functions are read-only HWND checks with no pointer arguments.
            let (exists, minimized) =
                unsafe { (IsWindow(Some(window)).as_bool(), IsIconic(window).as_bool()) };
            if !exists {
                drop(frames);
                self.source_closed();
                return None;
            }
            if minimized != frames.minimized {
                frames.minimized = minimized;
                if minimized {
                    frames.latest = None;
                    frames.calibrated = None;
                    let automatic = !frames.paused && frames.fps != 0;
                    frames.schedule.mode_changed(automatic, false);
                    transition = Some(StreamStatus::SourceMinimized);
                } else {
                    frames.first_frame_by = frames.first_frame_by.map(|_| now + FIRST_FRAME_BUDGET);
                    if let Err(error) = self.copy_latest(&mut frames) {
                        drop(frames);
                        self.fail(error.to_string());
                        return None;
                    }
                    transition = Some(StreamStatus::SourceRestored);
                }
            }
            if !minimized
                && frames
                    .first_frame_by
                    .is_some_and(|deadline| now >= deadline)
            {
                drop(frames);
                self.fail("WGC did not deliver a calibratable frame before the deadline".into());
                return None;
            }
        }
        let next = self
            .post_notice(&mut frames)
            .map_or(frames.check_at, |at| at.min(frames.check_at));
        drop(frames);
        if let Some(status) = transition {
            self.send(status);
        }
        Some(next)
    }

    fn copy_latest(&self, frames: &mut Frames) -> Result<()> {
        let fps = frames.automatic_fps();
        let Some(sample) = frames
            .latest
            .as_ref()
            .filter(|_| !frames.ended && !frames.minimized)
        else {
            return Ok(());
        };
        let Some(ticket) = frames.schedule.dxgi_copy(fps != 0, || true) else {
            return Ok(());
        };
        let had_notice = frames.schedule.notice_in(fps).is_some();
        // SAFETY: Sample holds its acquired BGRA8 frame from our pool, backed by the
        // shared device. buffer_size is its actual descriptor and the copy checks all bounds.
        unsafe {
            frames
                .texture
                .copy_capture_region(&sample.source, sample.buffer_size, sample.crop)
        }?;
        frames.schedule.copied(ticket, fps != 0);
        if self.post_notice(frames).is_some() && !had_notice {
            if let Some(waker) = &self.waker {
                waker.wake();
            }
        }
        Ok(())
    }

    fn post_notice(&self, frames: &mut Frames) -> Option<Instant> {
        let fps = frames.automatic_fps();
        if frames.schedule.notice_in(fps)?.is_zero() {
            frames.schedule.notified(notify::post_frame(
                self.waker.as_deref(),
                self.id,
                &self.pending,
            ));
        }
        frames
            .schedule
            .notice_in(fps)
            .map(|delay| Instant::now() + delay)
    }

    pub(super) fn take_frame(&self) -> Option<Arc<FrameTexture>> {
        let frames = self.lock();
        notify::take_pending(&self.pending).then(|| Arc::clone(&frames.texture))
    }

    pub(super) fn is_active(&self) -> bool {
        !self.lock().ended
    }

    pub(super) fn set_max_fps(&self, fps: u8) {
        self.change_mode(|frames| frames.fps = fps);
    }

    pub(super) fn set_paused(&self, paused: bool) {
        self.change_mode(|frames| frames.paused = paused);
    }

    fn change_mode(&self, edit: impl FnOnce(&mut Frames)) {
        let mut frames = self.lock();
        let was_automatic = frames.automatic_fps() != 0;
        edit(&mut frames);
        let automatic = frames.automatic_fps() != 0;
        frames.schedule.mode_changed(was_automatic, automatic);
        if automatic && !was_automatic {
            if let Err(error) = self.copy_latest(&mut frames) {
                drop(frames);
                self.fail(error.to_string());
            }
        }
    }

    pub(super) fn request_refresh(&self) {
        let result = {
            let mut frames = self.lock();
            frames.schedule.request_refresh();
            self.copy_latest(&mut frames)
        };
        if let Err(error) = result {
            self.fail(error.to_string());
        }
    }

    pub(super) fn update_crop(&self, crop: ScreenRect) -> std::result::Result<(), CaptureError> {
        validate_crop(crop).map_err(|_| CaptureError::InvalidRegion)?;
        let mut frames = self.lock();
        if frames.ended {
            return Err(CaptureError::Unsupported("The WGC stream has ended".into()));
        }
        if frames.selection == crop {
            return Ok(());
        }
        let texture = FrameTexture::new(Arc::clone(frames.texture.device()), crop.size())
            .map_err(|error| CaptureError::Platform(error.to_string()))?;
        frames.texture = Arc::new(texture);
        frames.selection = crop;
        frames.latest = None;
        frames.calibrated = None;
        frames.schedule.reset_texture();
        notify::take_pending(&self.pending);
        Ok(())
    }

    pub(super) fn source_closed(&self) {
        if self.end() {
            self.send(StreamStatus::SourceClosed);
        }
    }

    pub(super) fn fail(&self, reason: String) {
        if self.end() {
            self.send(StreamStatus::Fatal { reason });
        }
    }

    pub(super) fn stop(&self) {
        self.end();
        notify::take_pending(&self.pending);
    }

    fn end(&self) -> bool {
        let mut frames = self.lock();
        frames.latest = None;
        !std::mem::replace(&mut frames.ended, true)
    }

    pub(super) fn send(&self, status: StreamStatus) {
        self.sink.send(stream_event(self.id, status));
    }

    fn lock(&self) -> MutexGuard<'_, Frames> {
        self.frames
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }
}

fn validate_crop(crop: ScreenRect) -> Result<()> {
    if crop.is_empty() || crop.x < 0 || crop.y < 0 {
        Err(Error::new(
            E_INVALIDARG,
            "WGC requires a nonempty window-relative crop",
        ))
    } else {
        Ok(())
    }
}

pub(super) fn frame_texture(frame: &Direct3D11CaptureFrame) -> Result<ID3D11Texture2D> {
    let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
    // SAFETY: This WinRT surface exposes the owned D3D11 texture while its frame lives.
    unsafe { access.GetInterface() }
}

pub(super) fn try_acquire_frame(
    pool: &Direct3D11CaptureFramePool,
) -> Result<Option<AcquiredFrame>> {
    match pool.TryGetNextFrame() {
        Ok(frame) => Ok(Some(AcquiredFrame(frame))),
        // An empty queue can return a null interface with a success HRESULT.
        // The binding represents the null interface as an error.
        Err(error) if error.code().is_ok() => Ok(None),
        Err(error) => Err(error),
    }
}
