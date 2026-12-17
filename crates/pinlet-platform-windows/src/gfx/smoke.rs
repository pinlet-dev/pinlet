use std::{mem::size_of, rc::Rc, sync::Arc, thread};

use pinlet_core::{
    geometry::{PhysSize, ScreenRect},
    image::CpuImage,
};
use pinlet_ui::{Brush, Color, Painter, PointF, RectF, TextAlign, TextStyle};
use windows::{
    core::{Interface, Result},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::{
            Direct3D11::ID3D11Texture2D,
            Dxgi::{
                Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM},
                IDXGIAdapter1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_SCALING_STRETCH,
                DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            },
        },
        System::{
            Com::COINIT_APARTMENTTHREADED,
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::GetCurrentProcess,
        },
        UI::WindowsAndMessaging::{
            SetWindowPos, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, WNDCLASS_STYLES,
            WS_EX_NOREDIRECTIONBITMAP, WS_POPUP,
        },
    },
};

use crate::{
    runtime::{dpi, memtrim},
    win_util::{
        raii::ComScope,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
        wstr::from_wide_nul,
    },
};

use super::{read_bgra_texture, FrameTexture, GfxDevice, WindowSurface};

struct SmokeWindow;

impl WindowProcedure for SmokeWindow {
    fn message(&mut self, _: HWND, _: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        None
    }
}

#[test]
#[ignore = "requires a Windows desktop and a D3D11 hardware device"]
fn native_gpu_smoke() -> Result<()> {
    static CLASS: WindowClass = WindowClass::new("Pinlet.Gfx.Smoke", WNDCLASS_STYLES(0));
    dpi::enable_per_monitor_v2()?;
    let _com = ComScope::initialize(COINIT_APARTMENTTHREADED)?;
    let initial = PhysSize::new(360, 240);
    let window = Rc::new(CLASS.create(
        WindowOptions {
            title: "Pinlet GPU smoke",
            frame: ScreenRect::new(10, 10, initial.w, initial.h),
            style: WS_POPUP,
            extended_style: WS_EX_NOREDIRECTIONBITMAP,
            owner: None,
        },
        SmokeWindow,
    )?);
    let before = working_set_bytes()?;
    let device = GfxDevice::acquire()?;
    let weak = Arc::downgrade(&device);
    let other = thread::spawn(GfxDevice::acquire)
        .join()
        .expect("GPU acquisition worker did not panic")?;
    assert!(Arc::ptr_eq(&device, &other));
    drop(other);
    log_hardware_adapter(&device)?;

    let frame = verify_texture_round_trip(&device)?;
    let mut surface = WindowSurface::new(Rc::clone(&window), Arc::clone(&device), initial)?;
    verify_swap_chain(&device, &surface, initial)?;
    assert!(surface.present().is_err());
    drop(surface.begin_draw()?);
    assert!(surface.present().is_err());
    {
        let mut draw = surface.begin_draw()?;
        let mut painter = draw.painter();
        painter.push_clip_rounded(RectF::new(4., 4., 10., 10.), 3.);
        assert!(painter.finish().is_err());
    }
    assert!(surface.present().is_err());
    assert!(surface.resize(PhysSize::new(0, initial.h)).is_err());
    assert_eq!(surface.size(), initial);

    let hwnd = window.as_raw().expect("smoke HWND is live");
    let window_dpi = dpi::window_dpi(hwnd).expect("smoke HWND has DPI");
    for _ in 0..2 {
        draw_and_verify_pixels(&device, &mut surface, window_dpi)?;
        surface.present()?;
    }
    let resized = PhysSize::new(400, 270);
    // SAFETY: Buffer zero exists and its owned test reference remains valid until drop.
    let retained: ID3D11Texture2D =
        device.with_resource_lock(|| unsafe { surface.swap_chain().GetBuffer(0) })?;
    assert!(surface.resize(resized).is_err());
    assert_eq!(surface.size(), initial);
    drop(retained);
    draw_and_verify_pixels(&device, &mut surface, window_dpi)?;
    surface.present()?;
    // SAFETY: The live test window belongs to this UI thread; only its physical size changes.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            resized.w as i32,
            resized.h as i32,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE,
        )
    }?;
    surface.resize(resized)?;
    surface.resize(resized)?;
    verify_swap_chain(&device, &surface, resized)?;
    draw_and_verify_pixels(&device, &mut surface, window_dpi)?;
    surface.present()?;
    println!("D2D readback and Present passed at {window_dpi} DPI, including after resize");

    for invalid in [-0.01, 1.01, f32::NAN] {
        assert!(surface.set_opacity(invalid).is_err());
    }
    for opacity in [0.5, 0.0, 1.0] {
        surface.set_opacity(opacity)?;
    }
    println!("DirectComposition accepted opacity commits without another draw or present");
    let active = working_set_bytes()?;

    drop(frame);
    drop(surface);
    drop(window);
    assert_eq!(weak.strong_count(), 1);
    drop(device);
    assert!(weak.upgrade().is_none());
    memtrim::trim()?;
    let trimmed = working_set_bytes()?;
    println!("Windows working set in bytes: before device {before}, active {active}, after release and trim {trimmed}");

    let recreated = GfxDevice::acquire()?;
    assert_ne!(weak.as_ptr(), Arc::as_ptr(&recreated));
    let second = Arc::downgrade(&recreated);
    drop(recreated);
    assert!(second.upgrade().is_none());
    memtrim::trim()?;
    println!("The last Arc released the GPU device and the next acquisition recreated it");
    Ok(())
}

fn log_hardware_adapter(device: &GfxDevice) -> Result<()> {
    // SAFETY: GetAdapter queries the live DXGI device and returns an owned reference.
    let adapter: IDXGIAdapter1 = device
        .with_resource_lock(|| unsafe { device.dxgi_device().GetAdapter() })?
        .cast()?;
    // SAFETY: GetDesc1 only reads the live adapter's descriptor.
    let desc = device.with_resource_lock(|| unsafe { adapter.GetDesc1() })?;
    assert_eq!(desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32, 0);
    println!(
        "D3D11 hardware adapter: {}",
        from_wide_nul(&desc.Description)
    );
    Ok(())
}

fn verify_texture_round_trip(device: &Arc<GfxDevice>) -> Result<FrameTexture> {
    let image = CpuImage {
        size: PhysSize::new(2, 2),
        stride: 12,
        data: vec![
            7, 19, 231, 0, 4, 55, 99, 128, 0, 0, 0, 0, 88, 40, 16, 1, 24, 81, 65, 255,
        ],
    };
    let texture = FrameTexture::new(Arc::clone(device), image.size)?;
    assert!(texture.readback().is_err());
    texture.upload(&image)?;
    let expected = [
        7, 19, 231, 0, 4, 55, 99, 128, 88, 40, 16, 1, 24, 81, 65, 255,
    ];
    let updated = texture.readback()?;
    assert_eq!(updated.size, image.size);
    assert_eq!(updated.stride, 8);
    assert_eq!(updated.data, expected);
    let initialized = FrameTexture::from_image(Arc::clone(device), &image)?;
    assert_eq!(initialized.readback()?.data, expected);
    println!("Padded straight-alpha BGRA8 uploads and GPU readback matched byte-for-byte");
    Ok(texture)
}

fn verify_swap_chain(device: &GfxDevice, surface: &WindowSurface, size: PhysSize) -> Result<()> {
    // SAFETY: This reads the live swap chain's descriptor without changing the buffer state.
    let desc = device.with_resource_lock(|| unsafe { surface.swap_chain().GetDesc1() })?;
    assert_eq!((desc.Width, desc.Height), (size.w, size.h));
    assert_eq!(desc.SwapEffect, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL);
    assert_eq!(desc.Scaling, DXGI_SCALING_STRETCH);
    assert_eq!(desc.AlphaMode, DXGI_ALPHA_MODE_PREMULTIPLIED);
    assert_eq!(desc.Format, DXGI_FORMAT_B8G8R8A8_UNORM);
    assert_eq!(desc.BufferCount, 2);
    Ok(())
}

fn draw_and_verify_pixels(
    device: &GfxDevice,
    surface: &mut WindowSurface,
    expected_dpi: u32,
) -> Result<()> {
    let mut frame = surface.begin_draw()?;
    assert_eq!(frame.dpi(), expected_dpi);
    let mut painter = frame.painter();
    let scale = painter.dpi_scale();
    assert_eq!(scale, dpi::dpi_scale(expected_dpi));
    let red = Brush::Solid(Color {
        a: 0.5,
        ..Color::from_rgb8(255, 0, 0)
    });
    let green = Brush::Solid(Color::from_rgb8(0, 255, 0));
    let blue = Brush::Solid(Color::from_rgb8(0, 0, 255));
    painter.clear(Color::TRANSPARENT);
    painter.fill_rect(RectF::new(16., 10., 8., 8.), &red);
    painter.push_clip_rounded(RectF::new(32., 8., 24., 24.), 8.);
    painter.push_opacity(0.5);
    painter.fill_rect(RectF::new(24., 0., 40., 40.), &green);
    painter.pop_opacity();
    painter.pop_clip();
    let gradient = Brush::LinearGradient {
        from: PointF { x: 65., y: 8. },
        to: PointF { x: 95., y: 25. },
        stops: vec![
            (0.0, Color::from_rgb8(255, 255, 255)),
            (1.0, Color::from_rgb8(0, 0, 255)),
        ],
    };
    painter.fill_rounded_rect(RectF::new(65., 8., 30., 20.), 3., &gradient);
    painter.stroke_rounded_rect(RectF::new(8., 48., 24., 13.), 3., 1., &blue);
    painter.stroke_line(
        PointF { x: 36., y: 48. },
        PointF { x: 60., y: 61. },
        1.,
        &blue,
    );
    painter.fill_ellipse(PointF { x: 72., y: 52. }, 4., 3., &blue);
    let style = TextStyle {
        size_dip: 12.,
        weight: 600,
        color: Color::from_rgb8(255, 255, 255),
        align: TextAlign::Left,
        wrap: false,
    };
    let (width, height) = painter.measure_text("Pinlet · GPU", 150., &style);
    assert!(width.is_finite() && width > 0. && height.is_finite() && height > 0.);
    painter.draw_text("Pinlet · GPU", RectF::new(8., 72., 150., 25.), &style);
    painter.finish()?;
    frame.end_draw()?;

    // SAFETY: Buffer zero is valid for this D3D11 swap chain. The returned COM reference
    // is released within this draw before Present or a size change can occur.
    let buffer: ID3D11Texture2D =
        device.with_resource_lock(|| unsafe { surface.swap_chain().GetBuffer(0) })?;
    // SAFETY: Clear initialized the entire current buffer and EndDraw completed before readback.
    let CpuImage {
        size, data: pixels, ..
    } = unsafe { read_bgra_texture(device, &buffer, None) }?;
    assert_eq!(size, surface.size());
    let pixel = |x: f32, y: f32| {
        let x = (x * scale) as usize;
        let y = (y * scale) as usize;
        let offset = (y * size.w as usize + x) * 4;
        &pixels[offset..offset + 4]
    };
    assert_eq!(pixel(3., 3.), &[0, 0, 0, 0]);
    assert_eq!(pixel(33., 9.), &[0, 0, 0, 0]);
    assert_premultiplied(pixel(20., 14.), 2);
    assert_premultiplied(pixel(44., 20.), 1);
    assert_eq!(pixel(80., 18.)[3], 255);
    assert_eq!(pixel(72., 52.), &[255, 0, 0, 255]);
    let crop = ScreenRect::new((72. * scale) as i32, (52. * scale) as i32, 1, 1);
    // SAFETY: The same finished frame stays live, and this region lies within the back buffer.
    let cropped = unsafe { read_bgra_texture(device, &buffer, Some(crop)) }?;
    assert_eq!(cropped.size, crop.size());
    assert_eq!(cropped.data, pixel(72., 52.));

    let text_top = (72.0 * scale) as usize;
    let text_bottom = (97.0 * scale).ceil() as usize;
    if text_bottom <= size.h as usize {
        let row_bytes = size.w as usize * 4;
        assert!(
            pixels[text_top * row_bytes..text_bottom * row_bytes]
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] != 0),
            "DirectWrite produced no visible glyphs"
        );
    }
    Ok(())
}

fn assert_premultiplied(pixel: &[u8], channel: usize) {
    for (index, &value) in pixel.iter().enumerate() {
        if index == channel || index == 3 {
            assert!(
                (127..=129).contains(&value),
                "premultiplied pixel {pixel:?}"
            );
        } else {
            assert_eq!(value, 0, "premultiplied pixel {pixel:?}");
        }
    }
}

fn working_set_bytes() -> Result<usize> {
    let bytes = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: bytes,
        ..Default::default()
    };
    // SAFETY: The current process pseudo-handle is borrowed and the output fits the declared size.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, bytes) }.ok()?;
    Ok(counters.WorkingSetSize)
}
