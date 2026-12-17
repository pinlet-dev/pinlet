use std::rc::Rc;

use pinlet_core::geometry::ScreenRect;
use pinlet_platform::PlatformCapabilities;
use pinlet_ui::{Brush, Color, Painter, RectF, Theme};
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::{
            Dwm::{
                DwmFlush, DwmGetWindowAttribute, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
                DWM_SYSTEMBACKDROP_TYPE,
            },
            Gdi::{GetPixel, ValidateRect},
        },
        UI::WindowsAndMessaging::{
            SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_NCCALCSIZE,
            WM_PAINT, WNDCLASS_STYLES, WS_EX_NOREDIRECTIONBITMAP, WS_MINIMIZEBOX, WS_POPUP,
            WS_THICKFRAME,
        },
    },
};

use crate::{
    gfx::{GfxDevice, WindowSurface},
    runtime::dpi::{dpi_scale, enable_per_monitor_v2},
    system::{backdrop, os_version},
    win_util::{
        raii::OwnedHdc,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
    },
};

use super::window;

static CLASS: WindowClass = WindowClass::new("Pinlet.Test.Backdrop", WNDCLASS_STYLES(0));

struct Procedure;

impl WindowProcedure for Procedure {
    fn message(&mut self, hwnd: HWND, message: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        match message {
            WM_NCCALCSIZE => Some(LRESULT(0)),
            WM_PAINT => {
                // SAFETY: This fixture renders through a composition surface and has a live HWND.
                let _ = unsafe { ValidateRect(Some(hwnd), None) };
                Some(LRESULT(0))
            }
            _ => None,
        }
    }
}

#[test]
#[ignore = "displays a synthetic stripe pattern on the Windows test desktop"]
fn native_ui_backdrop_pixel_probe() -> Result<()> {
    enable_per_monitor_v2()?;
    let monitor = window::cursor_monitor()?;
    let frame = window::centered(monitor.work_area, monitor.dpi, 360.0, 240.0);
    let mut background = surface(frame, "Pinlet synthetic backdrop underlay", WS_POPUP, None)?;
    render(&mut background, true)?;
    show_fixture(&background)?;
    settle()?;
    let bare = measure(frame)?;
    assert!(
        bare.stripes >= 100 && bare.halves >= 70.0,
        "desktop must expose the synthetic stripe and half patterns, measurements={bare:?}"
    );

    let build = os_version::windows_build()?;
    let caps = PlatformCapabilities {
        os_build: build,
        rounded_window_corners: build >= 22_000,
        system_backdrop_blur: backdrop::supports_acrylic(build),
        ..Default::default()
    };
    let style = WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX;
    let mut control = surface(frame, "Pinlet backdrop control", style, None)?;
    render(&mut control, false)?;
    show_fixture(&control)?;
    settle()?;
    let translucent = measure(frame)?;
    drop(control);

    let mut sample = surface(frame, "Pinlet backdrop material probe", style, Some(&caps))?;
    render(&mut sample, false)?;
    show_fixture(&sample)?;
    settle()?;
    let material = measure(frame)?;
    let mut accepted = DWM_SYSTEMBACKDROP_TYPE::default();
    // SAFETY: This output matches the attribute type and the fixture HWND remains live.
    let get = unsafe {
        DwmGetWindowAttribute(
            sample.hwnd().unwrap(),
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw mut accepted).cast(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
    };
    println!(
        "build={build} dpi={} bare={bare:?} translucent={translucent:?} material={material:?} dwm_attribute={get:?}/{accepted:?}",
        monitor.dpi
    );
    assert!(
        translucent.stripes >= 40 && translucent.halves >= 28.0,
        "translucent composition must reveal the control stripes"
    );
    if caps.system_backdrop_blur && get.is_ok() && accepted == DWMSBT_TRANSIENTWINDOW {
        assert!(
            material.stripes < translucent.stripes / 2 && material.halves > 2.0,
            "Acrylic must suppress narrow stripes while passing some of the broad underlying luminance"
        );
    }
    Ok(())
}

fn surface(
    frame: ScreenRect,
    title: &str,
    style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE,
    caps: Option<&PlatformCapabilities>,
) -> Result<WindowSurface> {
    let window = CLASS.create(
        WindowOptions {
            title,
            frame,
            style,
            extended_style: WS_EX_NOREDIRECTIONBITMAP,
            owner: None,
        },
        Procedure,
    )?;
    if let Some(caps) = caps {
        let accepted = backdrop::apply(window.as_raw().unwrap(), caps, true);
        println!("DWM API accepted requested material: {accepted}");
    }
    WindowSurface::new(Rc::new(window), GfxDevice::acquire()?, frame.size())
}

fn render(surface: &mut WindowSurface, stripes: bool) -> Result<()> {
    let size = surface.size();
    let mut draw = surface.begin_draw()?;
    let scale = dpi_scale(draw.dpi());
    let (width, height) = (size.w as f32 / scale, size.h as f32 / scale);
    let mut painter = draw.painter();
    painter.clear(Color::TRANSPARENT);
    if stripes {
        for x in 0..(width / 6.0).ceil() as u32 {
            let low = if (x as f32) * 6.0 < width / 2.0 {
                8
            } else {
                132
            };
            let level = if x.is_multiple_of(2) { low } else { low + 112 };
            let brush = Brush::Solid(Color::from_rgb8(level, level, level));
            painter.fill_rect(RectF::new(x as f32 * 6.0, 0.0, 6.0, height), &brush);
        }
    } else {
        let tint = Color {
            a: 0.55,
            ..Theme::dark().surface
        };
        painter.fill_rect(RectF::new(0.0, 0.0, width, height), &Brush::Solid(tint));
    }
    painter.finish()?;
    draw.end_draw()?;
    surface.present()
}

fn show_fixture(surface: &WindowSurface) -> Result<()> {
    let hwnd = surface.hwnd().unwrap();
    window::show(hwnd, false);
    // SAFETY: The test makes only its own fixture HWND topmost for occlusion-free sampling.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        )
    }
}

fn settle() -> Result<()> {
    for _ in 0..4 {
        // SAFETY: This waits for queued composition updates without supplying a pointer.
        unsafe { DwmFlush() }?;
    }
    Ok(())
}

#[derive(Debug)]
struct Contrast {
    stripes: u8,
    halves: f64,
}

fn measure(frame: ScreenRect) -> Result<Contrast> {
    let dc = OwnedHdc::screen()?;
    let y = frame.y + frame.h as i32 / 2;
    let band = frame.w as i32 / 6;
    let mut stripes = 0;
    let mut averages = Vec::new();
    for start in [frame.x + band, frame.x + 4 * band] {
        let (mut min, mut max, mut sum) = (u8::MAX, 0, 0_u32);
        for x in start..start + band {
            // SAFETY: All sample coordinates are inside the synthetic fixture's client area.
            let pixel = unsafe { GetPixel(dc.as_raw(), x, y) };
            assert_ne!(pixel.0, u32::MAX, "screen pixel read failed");
            let red = pixel.0 as u8;
            min = min.min(red);
            max = max.max(red);
            sum += u32::from(red);
        }
        stripes = stripes.max(max - min);
        averages.push(f64::from(sum) / f64::from(band));
    }
    Ok(Contrast {
        stripes,
        halves: (averages[1] - averages[0]).abs(),
    })
}
