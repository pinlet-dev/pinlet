//! Dedicated background worker: WGC monitor capture -> D3D11 crop -> MF H.264 MP4 writer.

use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use pinlet_core::{
    controller::AppEvent,
    geometry::{PhysSize, ScreenRect},
    recording::RecordingParams,
};
use pinlet_platform::EventSink;
use windows::{
    core::{Error, Interface, Result},
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{E_FAIL, POINT},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0},
            Direct3D11::{
                D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX,
                D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
                D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                IDXGIDevice,
            },
            Gdi::{MonitorFromPoint, HMONITOR, MONITOR_DEFAULTTONEAREST},
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
            RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
        },
    },
};

use super::mf_writer::MfMp4Writer;

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

pub(super) struct SharedRecordingControl {
    pub stop: AtomicBool,
    pub discard: AtomicBool,
    pub paused: AtomicBool,
    pub elapsed_ms: AtomicU64,
    pub finished: AtomicBool,
}

impl SharedRecordingControl {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            stop: AtomicBool::new(false),
            discard: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            elapsed_ms: AtomicU64::new(0),
            finished: AtomicBool::new(false),
        })
    }
}

pub(super) struct RecorderWorker {
    control: Arc<SharedRecordingControl>,
    handle: Option<JoinHandle<()>>,
}

impl RecorderWorker {
    pub(super) fn spawn(
        params: RecordingParams,
        monitor_bounds: ScreenRect,
        sink: Arc<dyn EventSink>,
    ) -> std::result::Result<(Self, Arc<SharedRecordingControl>), String> {
        let control = SharedRecordingControl::new();
        let worker_control = Arc::clone(&control);
        let handle = thread::Builder::new()
            .name("pinlet-recorder".into())
            .spawn(move || {
                let outcome = run_worker(&params, monitor_bounds, &worker_control);
                worker_control.finished.store(true, Ordering::Release);
                if worker_control.discard.load(Ordering::Acquire) {
                    let _ = std::fs::remove_file(&params.output_path);
                    sink.send(AppEvent::RecordingCancelled);
                } else {
                    match outcome {
                        Ok(()) => sink.send(AppEvent::RecordingFinished(Ok(params.output_path))),
                        Err(error) => {
                            let _ = std::fs::remove_file(&params.output_path);
                            sink.send(AppEvent::RecordingFinished(Err(error.to_string())));
                        }
                    }
                }
            })
            .map_err(|error| format!("Could not spawn recording thread: {error}"))?;
        Ok((
            Self {
                control: Arc::clone(&control),
                handle: Some(handle),
            },
            control,
        ))
    }

    pub(super) fn request_stop(&self, discard: bool) {
        if discard {
            self.control.discard.store(true, Ordering::Release);
        }
        self.control.stop.store(true, Ordering::Release);
    }

    pub(super) fn join(&mut self) {
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for RecorderWorker {
    fn drop(&mut self) {
        self.request_stop(false);
        self.join();
    }
}

struct WinRtMtaGuard(bool);

impl WinRtMtaGuard {
    fn enter() -> Self {
        // SAFETY: Initializes a multithreaded WinRT apartment on the dedicated recorder thread.
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
        Self(initialized)
    }
}

impl Drop for WinRtMtaGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances the successful RoInitialize call on this same thread.
            unsafe { RoUninitialize() };
        }
    }
}

fn run_worker(
    params: &RecordingParams,
    monitor_bounds: ScreenRect,
    control: &SharedRecordingControl,
) -> Result<()> {
    let _winrt = WinRtMtaGuard::enter();
    let hmonitor = monitor_handle(monitor_bounds)?;
    let (d3d_device, d3d_ctx, winrt_device) = create_d3d_pair()?;

    let factory: IGraphicsCaptureItemInterop = windows::core::factory::<GraphicsCaptureItem, _>()?;
    // SAFETY: Creates a WGC GraphicsCaptureItem for the live monitor handle.
    let item: GraphicsCaptureItem = unsafe { factory.CreateForMonitor(hmonitor) }?;
    let item_size = item.Size()?;
    if item_size.Width <= 0 || item_size.Height <= 0 {
        return Err(Error::new(E_FAIL, "WGC reported an empty monitor size"));
    }

    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt_device, FORMAT, 2, item_size)?;
    let session = pool.CreateCaptureSession(&item)?;
    let _ = session.SetIsCursorCaptureEnabled(true);
    let _ = session.SetIsBorderRequired(false);
    session.StartCapture()?;

    let _cleanup = CaptureGuard {
        session: session.clone(),
        pool: pool.clone(),
    };

    let staging = create_staging_texture(&d3d_device, PhysSize::new(params.width, params.height))?;
    let writer = MfMp4Writer::create(params)?;

    let local_crop = params.local_crop(monitor_bounds);
    let frame_interval = Duration::from_secs_f64(1.0 / f64::from(params.fps));
    let frame_dur_100ns = (10_000_000_i64) / i64::from(params.fps);
    let mut bgra = vec![0_u8; (params.width * params.height * 4) as usize];
    let mut have_frame = false;
    let mut active_100ns: i64 = 0;
    let mut next_tick = Instant::now();

    while !control.stop.load(Ordering::Acquire) {
        // Drain any newly arrived WGC frames and keep the most recent one.
        let mut latest_tex = None;
        loop {
            match pool.TryGetNextFrame() {
                Ok(frame) => {
                    let surface = frame.Surface()?;
                    let access: IDirect3DDxgiInterfaceAccess = surface.cast()?;
                    // SAFETY: Exposes the underlying ID3D11Texture2D while `frame` lives.
                    let tex: ID3D11Texture2D = unsafe { access.GetInterface() }?;
                    latest_tex = Some((frame, tex));
                }
                Err(error) if error.code().is_ok() => break,
                Err(_) => break,
            }
        }

        if let Some((frame, source_tex)) = latest_tex {
            copy_cropped_bgra(
                &d3d_ctx,
                &source_tex,
                &staging,
                local_crop,
                params.width,
                params.height,
                &mut bgra,
            )?;
            have_frame = true;
            let _ = frame.Close();
        }

        let paused = control.paused.load(Ordering::Acquire);
        if !paused && have_frame {
            writer.write_bgra_frame(&bgra, active_100ns, frame_dur_100ns)?;
            active_100ns = active_100ns.saturating_add(frame_dur_100ns);
            control
                .elapsed_ms
                .store((active_100ns / 10_000) as u64, Ordering::Relaxed);
        }

        next_tick += frame_interval;
        let now = Instant::now();
        if next_tick > now {
            thread::sleep(next_tick - now);
        } else {
            next_tick = now;
        }
    }

    if control.discard.load(Ordering::Acquire) {
        drop(writer);
        return Ok(());
    }
    writer.finalize()
}

struct CaptureGuard {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
}

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

fn monitor_handle(bounds: ScreenRect) -> Result<HMONITOR> {
    let center = bounds.center();
    // SAFETY: MonitorFromPoint is a pure query returning the monitor containing `center`.
    let handle = unsafe {
        MonitorFromPoint(
            POINT {
                x: center.x,
                y: center.y,
            },
            MONITOR_DEFAULTTONEAREST,
        )
    };
    if handle.0.is_null() {
        Err(Error::new(E_FAIL, "Could not resolve recording monitor"))
    } else {
        Ok(handle)
    }
}

fn create_d3d_pair() -> Result<(ID3D11Device, ID3D11DeviceContext, IDirect3DDevice)> {
    let mut device = None;
    let mut context = None;
    let levels = [D3D_FEATURE_LEVEL_11_0];
    // SAFETY: Creates a dedicated D3D11 hardware device for the background recorder thread.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            windows::Win32::Foundation::HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }?;
    let device = device.ok_or_else(|| Error::new(E_FAIL, "D3D11 device missing"))?;
    let context = context.ok_or_else(|| Error::new(E_FAIL, "D3D11 context missing"))?;
    let dxgi: IDXGIDevice = device.cast()?;
    // SAFETY: Wraps our live IDXGIDevice into a WinRT IDirect3DDevice.
    let winrt: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }?.cast()?;
    Ok((device, context, winrt))
}

fn create_staging_texture(device: &ID3D11Device, size: PhysSize) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: size.w,
        Height: size.h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut texture = None;
    // SAFETY: Creates a CPU-readable staging texture matching the cropped frame size.
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }?;
    texture.ok_or_else(|| Error::new(E_FAIL, "CreateTexture2D returned null"))
}

fn copy_cropped_bgra(
    ctx: &ID3D11DeviceContext,
    src: &ID3D11Texture2D,
    staging: &ID3D11Texture2D,
    crop: ScreenRect,
    width: u32,
    height: u32,
    out: &mut [u8],
) -> Result<()> {
    let mut src_desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: Reads the source WGC texture descriptor.
    unsafe { src.GetDesc(&mut src_desc) };
    let left = (crop.x.max(0) as u32).min(src_desc.Width.saturating_sub(1));
    let top = (crop.y.max(0) as u32).min(src_desc.Height.saturating_sub(1));
    let copy_w = width.min(src_desc.Width.saturating_sub(left));
    let copy_h = height.min(src_desc.Height.saturating_sub(top));
    let src_box = D3D11_BOX {
        left,
        top,
        front: 0,
        right: left + copy_w,
        bottom: top + copy_h,
        back: 1,
    };

    // SAFETY: Copies the bounded sub-rectangle into our same-device staging texture.
    unsafe {
        ctx.CopySubresourceRegion(staging, 0, 0, 0, 0, src, 0, Some(&src_box));
    }

    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: Maps our exclusive staging texture for synchronous CPU readback.
    unsafe { ctx.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }?;
    let row_bytes = (copy_w * 4) as usize;
    let dst_stride = (width * 4) as usize;
    let src_pitch = mapped.RowPitch as usize;
    if !mapped.pData.is_null() && src_pitch >= row_bytes {
        for y in 0..(copy_h as usize) {
            // SAFETY: Both pointers stay within their respective mapped/allocated buffers.
            unsafe {
                let src_row = (mapped.pData as *const u8).add(y * src_pitch);
                let dst_row = out.as_mut_ptr().add(y * dst_stride);
                std::ptr::copy_nonoverlapping(src_row, dst_row, row_bytes);
            }
        }
    }
    // SAFETY: Balances the successful Map call on `staging`.
    unsafe { ctx.Unmap(staging, 0) };
    Ok(())
}

// Keep unused import check satisfied if SizeInt32 is ever referenced.
const _: fn(SizeInt32) = |_| {};
