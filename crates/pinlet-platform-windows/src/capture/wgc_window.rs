//! Borderless Windows Graphics Capture sessions and their stream handles.

mod frames;
mod selftest;

pub use selftest::selftest_wgc_calibration;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{Arc, Weak},
    time::Instant,
};

use pinlet_core::{
    controller::{AppEvent, StreamStatus},
    geometry::{PhysSize, ScreenRect},
    widget::{WidgetId, WindowToken},
};
use pinlet_platform::{
    CaptureError, CaptureSource, CaptureStream, EventSink, StreamId, StreamRequest,
};
use windows::{
    core::{AgileReference, Error, IInspectable, Interface, Result},
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{E_ACCESSDENIED, E_INVALIDARG, E_NOINTERFACE, HWND},
        Graphics::Dxgi::IDXGIDevice,
        System::WinRT::{
            Direct3D11::CreateDirect3D11DeviceFromDXGIDevice,
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
    },
};

use self::frames::WindowFrames;
use crate::{
    gfx::{FrameTexture, GfxDevice},
    runtime::waker::WindowWaker,
};

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const BUFFERS: i32 = 2;

/// UI-thread index for the active WGC frame producers.
#[derive(Default)]
pub(crate) struct WindowCaptures {
    permitted: Cell<bool>,
    revoked: RefCell<Option<String>>,
    frames: RefCell<HashMap<StreamId, Weak<WindowFrames>>>,
    waker: Option<Arc<WindowWaker>>,
}

impl WindowCaptures {
    pub(crate) fn new(waker: Option<Arc<WindowWaker>>) -> Self {
        Self {
            waker,
            ..Self::default()
        }
    }

    pub(crate) fn set_permitted(&self, permitted: bool) {
        self.permitted.set(permitted);
    }

    pub(crate) fn is_permitted(&self) -> bool {
        self.permitted.get()
    }

    pub(crate) fn take_revocation(&self) -> Option<String> {
        self.revoked.borrow_mut().take()
    }

    fn revoke(&self, error: &Error) {
        self.set_permitted(false);
        let reason = format!("Windows could not disable the WGC border: {error}");
        *self.revoked.borrow_mut() = Some(reason.clone());
        let active: Vec<_> = self
            .frames
            .borrow()
            .values()
            .filter_map(Weak::upgrade)
            .collect();
        for frames in active {
            frames.fail(reason.clone());
        }
    }

    pub(super) fn subscribe(
        &self,
        request: StreamRequest,
        sink: Arc<dyn EventSink>,
    ) -> std::result::Result<Box<dyn CaptureStream>, CaptureError> {
        if !self.is_permitted() {
            return Err(CaptureError::Unsupported(
                "Borderless WGC permission is unavailable".into(),
            ));
        }
        let CaptureSource::Window { window, crop } = request.source else {
            return Err(CaptureError::InvalidRegion);
        };
        if self
            .frames
            .borrow()
            .get(&request.id)
            .and_then(Weak::upgrade)
            .is_some_and(|frames| frames.is_active())
        {
            return Err(CaptureError::Platform(
                "Window capture stream is already active".into(),
            ));
        }
        usize::try_from(request.id.0)
            .map_err(|_| CaptureError::Platform("Stream ID exceeds WPARAM".into()))?;
        let stream = WindowStream::start(window, crop, &request, sink, self)
            .map_err(|error| CaptureError::Platform(format!("Starting borderless WGC: {error}")))?;
        self.frames
            .borrow_mut()
            .insert(request.id, Arc::downgrade(&stream.frames));
        Ok(Box::new(stream))
    }

    pub(crate) fn take_frame(&self, id: StreamId) -> Option<Arc<FrameTexture>> {
        self.frames.borrow().get(&id)?.upgrade()?.take_frame()
    }

    pub(crate) fn tick(&self, now: Instant) -> Option<Instant> {
        let mut earliest = None;
        self.frames.borrow_mut().retain(|_, weak| {
            let Some(frames) = weak.upgrade() else {
                return false;
            };
            if let Some(deadline) = frames.tick(now) {
                earliest =
                    Some(earliest.map_or(deadline, |previous: Instant| previous.min(deadline)));
            }
            true
        });
        earliest
    }
}

struct WindowStream {
    native: NativeCapture,
    frames: Arc<WindowFrames>,
    window: WindowToken,
    id: StreamId,
}

impl WindowStream {
    fn start(
        window: WindowToken,
        crop: ScreenRect,
        request: &StreamRequest,
        sink: Arc<dyn EventSink>,
        captures: &WindowCaptures,
    ) -> Result<Self> {
        let device = GfxDevice::acquire()?;
        let mut native = NativeCapture::open(hwnd(window), &device)?;
        native.set_rate(request.max_fps.min(60))?;
        let frames = Arc::new(WindowFrames::new(
            window,
            crop,
            request,
            sink,
            captures.waker.clone(),
            device,
            &native,
        )?);
        let weak = Arc::downgrade(&frames);
        let arrived =
            TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |pool, _| {
                run_callback(&weak, |frames| {
                    if let Some(pool) = pool.as_ref() {
                        frames.arrived(pool)?;
                    }
                    Ok(())
                });
                Ok(())
            });
        native.frame_token = Some(native.pool.FrameArrived(&arrived)?);
        let weak = Arc::downgrade(&frames);
        let closed = TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| {
            run_callback(&weak, |frames| {
                frames.source_closed();
                Ok(())
            });
            Ok(())
        });
        native.closed_token = Some(native.item.Closed(&closed)?);
        native.start(|error| captures.revoke(error))?;
        frames.send(StreamStatus::Started);
        Ok(Self {
            native,
            frames,
            window,
            id: request.id,
        })
    }
}

fn run_callback(weak: &Weak<WindowFrames>, action: impl FnOnce(&WindowFrames) -> Result<()>) {
    let Some(frames) = weak.upgrade() else { return };
    if catch_unwind(AssertUnwindSafe(|| {
        if let Err(error) = action(&frames) {
            frames.fail(error.to_string());
        }
    }))
    .is_err()
    {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            frames.fail("A WGC callback panicked".into())
        }));
    }
}

impl CaptureStream for WindowStream {
    fn id(&self) -> StreamId {
        self.id
    }

    fn set_max_fps(&mut self, fps: u8) {
        let fps = fps.min(60);
        if let Err(error) = self.native.set_rate(fps) {
            self.frames
                .fail(format!("Setting the WGC update interval: {error}"));
        } else {
            self.frames.set_max_fps(fps);
        }
    }

    fn set_paused(&mut self, paused: bool) {
        self.frames.set_paused(paused);
    }

    fn request_refresh(&mut self) {
        self.frames.request_refresh();
    }

    fn update_source(&mut self, source: CaptureSource) -> std::result::Result<(), CaptureError> {
        match source {
            CaptureSource::Window { window, crop } if window == self.window => {
                self.frames.update_crop(crop)
            }
            _ => Err(CaptureError::Unsupported(
                "Switching the source window requires a new capture session".into(),
            )),
        }
    }

    fn stop(self: Box<Self>) {
        drop(self);
    }
}

impl Drop for WindowStream {
    fn drop(&mut self) {
        self.frames.stop();
    }
}

struct NativeCapture {
    item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    device: AgileReference<IDirect3DDevice>,
    size: PhysSize,
    frame_token: Option<i64>,
    closed_token: Option<i64>,
}

impl NativeCapture {
    /// The caller has a live WinRT apartment and an Allowed borderless probe result.
    fn open(window: HWND, gfx: &GfxDevice) -> Result<Self> {
        let factory: IGraphicsCaptureItemInterop =
            windows::core::factory::<GraphicsCaptureItem, _>()?;
        // SAFETY: The interop factory validates the HWND and returns an owned capture item.
        let item: GraphicsCaptureItem = unsafe { factory.CreateForWindow(window) }?;
        let size = item.Size()?;
        let initial = pixel_size(size)?;
        let dxgi: IDXGIDevice = gfx.d3d_device().cast()?;
        // SAFETY: The shared D3D11 device supplies a live IDXGIDevice for the WinRT wrapper.
        let device: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }?.cast()?;
        let shared_device = AgileReference::new(&device)?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, BUFFERS, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        let native = Self {
            item,
            pool,
            session,
            device: shared_device,
            size: initial,
            frame_token: None,
            closed_token: None,
        };
        native.session.SetIsCursorCaptureEnabled(false)?;
        Ok(native)
    }

    fn start(&self, border_error: impl FnOnce(&Error)) -> Result<()> {
        self.disable_border().inspect_err(border_error)?;
        self.session.StartCapture()
    }

    fn disable_border(&self) -> Result<()> {
        self.session.SetIsBorderRequired(false)?;
        if self.session.IsBorderRequired()? {
            return Err(Error::new(
                E_ACCESSDENIED,
                "Windows still requires a capture border",
            ));
        }
        Ok(())
    }

    fn set_rate(&self, fps: u8) -> Result<()> {
        if fps == 0 {
            return Ok(());
        }
        let interval = TimeSpan {
            Duration: 10_000_000_u64.div_ceil(u64::from(fps)) as i64,
        };
        match self.session.SetMinUpdateInterval(interval) {
            Err(error) if error.code() == E_NOINTERFACE => Ok(()),
            result => result,
        }
    }
}

impl Drop for NativeCapture {
    fn drop(&mut self) {
        if let Some(token) = self.frame_token {
            let _ = self.pool.RemoveFrameArrived(token);
        }
        if let Some(token) = self.closed_token {
            let _ = self.item.RemoveClosed(token);
        }
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

fn pixel_size(size: SizeInt32) -> Result<PhysSize> {
    if size.Width > 0 && size.Height > 0 {
        Ok(PhysSize::new(size.Width as u32, size.Height as u32))
    } else {
        Err(Error::new(
            E_INVALIDARG,
            "WGC reported an empty content size",
        ))
    }
}

fn hwnd(window: WindowToken) -> HWND {
    HWND(window.0 as usize as *mut _)
}

fn stream_event(id: StreamId, status: StreamStatus) -> AppEvent {
    AppEvent::Stream {
        id: WidgetId(id.0),
        status,
    }
}
