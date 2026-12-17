mod capture_affinity_tests;

use std::{sync::Mutex, thread};

use pinlet_core::{
    config::AppConfig,
    controller::{AppEvent, WidgetEvent},
    geometry::MonitorInfo,
    image::CpuImage,
    widget::{constrain_aspect, Opacity, ResizeEdge, WidgetId, WidgetMode, WidgetState},
};
use pinlet_platform::{PlatformCapabilities, ScreenCapturer};
use pinlet_ui::{Color, Painter};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, POINT, WPARAM},
    Graphics::{
        Dwm::{DwmFlush, DWMWCP_DONOTROUND},
        Gdi::GetPixel,
    },
    UI::{
        Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState, VK_SHIFT},
        WindowsAndMessaging::{
            DestroyWindow, GetForegroundWindow, GetWindowDisplayAffinity, SendMessageW,
            SetWindowDisplayAffinity, WindowFromPoint, GWL_STYLE, HTBOTTOM, HTBOTTOMLEFT,
            HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
            HTTRANSPARENT, MINMAXINFO, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WMSZ_BOTTOM,
            WMSZ_BOTTOMLEFT, WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP, WMSZ_TOPLEFT,
            WMSZ_TOPRIGHT, WM_CLOSE, WM_DPICHANGED, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE,
            WM_GETMINMAXINFO, WM_MOUSEWHEEL, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCMOUSELEAVE,
            WM_NCMOUSEMOVE, WM_SIZING, WNDCLASS_STYLES, WS_EX_WINDOWEDGE,
        },
    },
};

use crate::{
    capture::WindowsCapturer,
    gfx::{GfxDevice, WindowSurface},
    monitors::enumerate_monitors,
    runtime::dpi::{dpi_scale, enable_per_monitor_v2},
    win_util::{raii::OwnedHdc, wndclass::WindowProcedure},
};

use super::*;

#[derive(Default)]
struct Events(Mutex<Vec<AppEvent>>);

impl EventSink for Events {
    fn send(&self, event: AppEvent) {
        self.0.lock().unwrap().push(event);
    }
}

impl Events {
    fn take(&self) -> Vec<WidgetEvent> {
        std::mem::take(&mut *self.0.lock().unwrap())
            .into_iter()
            .map(|event| match event {
                AppEvent::Widget {
                    id: WidgetId(3),
                    event,
                } => event,
                other => panic!("Unexpected widget output: {other:?}"),
            })
            .collect()
    }
}

fn spec(frame: ScreenRect, visible: bool) -> WidgetWindowSpec {
    let mut state = WidgetState::from_selection(
        WidgetId(3),
        frame,
        WidgetMode::Snapshot,
        &AppConfig::default().widget,
        0,
    );
    state.visible = visible;
    let mut image = CpuImage::new_zeroed(frame.size());
    for (index, pixel) in image.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (index as u32 % frame.w) as u8;
        let y = (index as u32 / frame.w) as u8;
        *pixel = [y, x, 220, 255];
    }
    WidgetWindowSpec {
        state,
        initial_image: Some(image),
        wheel_opacity_step: 0.05,
    }
}

fn send(hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> isize {
    // SAFETY: Tests use a live same-thread widget. Where needed, lParam points to an
    // initialized message payload on the calling stack until this synchronous call returns.
    unsafe { SendMessageW(hwnd, message, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
}

fn mouse_point(x: i32, y: i32) -> isize {
    (u32::from(x as i16 as u16) | (u32::from(y as i16 as u16) << 16)) as isize
}

fn wheel(hwnd: HWND, delta: i16, ctrl: bool) {
    let flags = if ctrl { 0x0008 } else { 0 };
    send(
        hwnd,
        WM_MOUSEWHEEL,
        (usize::from(delta as u16) << 16) | flags,
        0,
    );
}

#[test]
#[ignore = "creates D3D11 composition windows and sends Win32 messages on a desktop"]
fn native_widget_geometry_and_events() {
    enable_per_monitor_v2().unwrap();
    let events = Arc::new(Events::default());
    let frame = ScreenRect::new(-220, -160, 160, 96);
    let widget = WidgetWindow::create(spec(frame, false), events.clone()).unwrap();
    let hwnd = widget.hwnd().unwrap();
    assert_eq!(window_frame(hwnd).unwrap(), frame);

    for (x, y, expected) in [
        (0, 0, HTTOPLEFT),
        (159, 0, HTTOPRIGHT),
        (0, 95, HTBOTTOMLEFT),
        (159, 95, HTBOTTOMRIGHT),
        (0, 48, HTLEFT),
        (159, 48, HTRIGHT),
        (80, 0, HTTOP),
        (80, 95, HTBOTTOM),
        (80, 48, HTCAPTION),
    ] {
        assert_eq!(
            send(hwnd, WM_NCHITTEST, 0, mouse_point(frame.x + x, frame.y + y)),
            expected as isize
        );
    }

    let proposal = ScreenRect::new(-240, -180, 190, 137);
    for (code, edge) in [
        (WMSZ_LEFT, ResizeEdge::Left),
        (WMSZ_RIGHT, ResizeEdge::Right),
        (WMSZ_TOP, ResizeEdge::Top),
        (WMSZ_BOTTOM, ResizeEdge::Bottom),
        (WMSZ_TOPLEFT, ResizeEdge::TopLeft),
        (WMSZ_TOPRIGHT, ResizeEdge::TopRight),
        (WMSZ_BOTTOMLEFT, ResizeEdge::BottomLeft),
        (WMSZ_BOTTOMRIGHT, ResizeEdge::BottomRight),
    ] {
        let mut adjusted = native_rect(proposal).unwrap();
        assert_eq!(
            send(hwnd, WM_SIZING, code as usize, &raw mut adjusted as isize),
            1
        );
        assert_eq!(
            screen_rect(adjusted).unwrap(),
            constrain_aspect(proposal, edge, frame.size().aspect().unwrap())
        );
    }

    let mut keyboard = [0; 256];
    // SAFETY: The array is writable and matches the 256-key state of this test thread.
    unsafe { GetKeyboardState(&mut keyboard) }.unwrap();
    let mut shift = keyboard;
    shift[usize::from(VK_SHIFT.0)] |= 0x80;
    // SAFETY: SetKeyboardState updates only the Win32 message state for this test thread.
    unsafe { SetKeyboardState(&shift) }.unwrap();
    let mut adjusted = native_rect(proposal).unwrap();
    send(
        hwnd,
        WM_SIZING,
        WMSZ_BOTTOMRIGHT as usize,
        &raw mut adjusted as isize,
    );
    // SAFETY: Restore the saved Win32 keyboard state of this thread.
    unsafe { SetKeyboardState(&keyboard) }.unwrap();
    assert_eq!(screen_rect(adjusted).unwrap(), proposal);

    let mut info = MINMAXINFO::default();
    send(hwnd, WM_GETMINMAXINFO, 0, &raw mut info as isize);
    assert_eq!((info.ptMinTrackSize.x, info.ptMinTrackSize.y), (32, 32));
    assert!(info.ptMaxTrackSize.x > 32 && info.ptMaxTrackSize.y > 32);
    let suggestion = native_rect(proposal).unwrap();
    send(
        hwnd,
        WM_DPICHANGED,
        192 | (192 << 16),
        &raw const suggestion as isize,
    );
    assert_eq!(window_frame(hwnd).unwrap(), frame);

    wheel(hwnd, -45, false);
    assert!(events.take().is_empty());
    wheel(hwnd, -195, false);
    wheel(hwnd, 240, true);
    send(hwnd, WM_NCLBUTTONDBLCLK, HTCAPTION as usize, 0);
    assert!(matches!(
        events.take().as_slice(),
        [
            WidgetEvent::OpacityWheel { notches: -2 },
            WidgetEvent::ScaleWheel { notches: 2 },
            WidgetEvent::CloseRequested
        ]
    ));
    assert_eq!(window_frame(hwnd).unwrap(), frame);

    send(hwnd, WM_ENTERSIZEMOVE, 0, 0);
    let resized = ScreenRect::new(-260, -190, 192, 120);
    widget
        .apply_patch(WidgetPatch {
            frame: Some(resized),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        widget.view.borrow().renderer.as_ref().unwrap().size(),
        resized.size()
    );
    assert!(widget.view.borrow().interactive);
    assert!(events.take().is_empty());
    send(hwnd, WM_EXITSIZEMOVE, 0, 0);
    assert!(!widget.view.borrow().interactive);
    assert!(matches!(events.take().as_slice(), [WidgetEvent::Resized(rect)] if *rect == resized));

    send(hwnd, WM_ENTERSIZEMOVE, 0, 0);
    let moved = resized.translate(11, -6);
    widget
        .apply_patch(WidgetPatch {
            frame: Some(moved),
            ..Default::default()
        })
        .unwrap();
    send(hwnd, WM_EXITSIZEMOVE, 0, 0);
    assert!(matches!(events.take().as_slice(), [WidgetEvent::Moved(rect)] if *rect == moved));

    patch_interaction(&widget, Interaction::Locked);
    assert_eq!(
        send(hwnd, WM_NCHITTEST, 0, mouse_point(moved.x, moved.y)),
        HTCLIENT as isize
    );
    wheel(hwnd, 120, true);
    wheel(hwnd, 120, false);
    assert!(matches!(
        events.take().as_slice(),
        [
            WidgetEvent::ScaleWheel { notches: 1 },
            WidgetEvent::OpacityWheel { notches: 1 }
        ]
    ));
    send(hwnd, WM_CLOSE, 0, 0);
    assert!(matches!(
        events.take().as_slice(),
        [WidgetEvent::CloseRequested]
    ));
    // SAFETY: This test owns the live widget on the current Win32 thread.
    unsafe { DestroyWindow(hwnd) }.unwrap();
    assert!(widget.window.as_raw().is_none());
    assert!(widget.view.borrow().renderer.is_none());

    let small = ScreenRect::new(-277, -135, 8, 8);
    let widget = WidgetWindow::create(spec(small, true), events).unwrap();
    assert_eq!(window_frame(widget.hwnd().unwrap()).unwrap(), small);
    println!("Exact frames at negative X/Y, all eight hit codes and sizing edges, 32 px minimum, Shift, ignored DPI rect, wheel, reset, move, resize and cleanup verified.");
}

struct Backdrop;

impl WindowProcedure for Backdrop {
    fn message(&mut self, _: HWND, _: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        None
    }
}

static BACKDROP_CLASS: WindowClass =
    WindowClass::new("Pinlet.Widget.Test.Backdrop", WNDCLASS_STYLES(0));
const BACKDROP_PIXEL: u32 = 0x00803c14;

fn solid_popup(frame: ScreenRect, color: Color) -> (Rc<OwnedHwnd>, WindowSurface) {
    let window = Rc::new(
        BACKDROP_CLASS
            .create(
                WindowOptions {
                    title: "Pinlet widget test backdrop",
                    frame,
                    style: WS_POPUP,
                    extended_style: WS_EX_TOPMOST
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_NOREDIRECTIONBITMAP,
                    owner: None,
                },
                Backdrop,
            )
            .unwrap(),
    );
    let mut surface =
        WindowSurface::new(window.clone(), GfxDevice::acquire().unwrap(), frame.size()).unwrap();
    let mut draw = surface.begin_draw().unwrap();
    let mut painter = draw.painter();
    painter.clear(color);
    painter.finish().unwrap();
    draw.end_draw().unwrap();
    surface.present().unwrap();
    show(window.as_raw().unwrap(), true);
    (window, surface)
}

fn patch_interaction(widget: &WidgetWindow, interaction: Interaction) {
    widget
        .apply_patch(WidgetPatch {
            interaction: Some(interaction),
            ..Default::default()
        })
        .unwrap();
}

fn patch_opacity(widget: &WidgetWindow, opacity: f32) {
    widget
        .apply_patch(WidgetPatch {
            opacity: Some(Opacity::new(opacity)),
            ..Default::default()
        })
        .unwrap();
}

fn pixel(x: i32, y: i32) -> u32 {
    let dc = OwnedHdc::screen().unwrap();
    // SAFETY: The DC is live and the test only samples its own on-screen fixture.
    unsafe { GetPixel(dc.as_raw(), x, y) }.0
}

fn flush() {
    // SAFETY: Waits for desktop composition without passing any caller-owned pointers.
    unsafe { DwmFlush() }.unwrap();
}

fn select_at(point: POINT) -> usize {
    // A foreign thread cannot rely on the widget's same-thread HTTRANSPARENT response.
    thread::spawn(move || {
        // SAFETY: The point is in the test fixture and no input is injected.
        unsafe { WindowFromPoint(point) }.0 as usize
    })
    .join()
    .unwrap()
}

fn assert_affinity(hwnd: HWND) {
    let mut affinity = 0;
    // SAFETY: The widget is live and affinity is a writable DWORD.
    unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) }.unwrap();
    assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE.0);
}

fn sample_only_synthetic_pixels(hwnd: HWND) {
    // SAFETY: The test window displays only generated pixels. Permit reading its
    // composition from the screen DC until affinity is restored.
    unsafe { SetWindowDisplayAffinity(hwnd, WDA_NONE) }.unwrap();
    flush();
}

#[test]
#[ignore = "samples two synthetic windows on the signed-in desktop compositor"]
fn native_widget_clickthrough_pixels_and_target() {
    enable_per_monitor_v2().unwrap();
    let desktop = enumerate_monitors().unwrap();
    assert!(!desktop.monitors.is_empty());
    for monitor in &desktop.monitors {
        check_desktop_widget(monitor);
    }
}

fn check_desktop_widget(monitor: &MonitorInfo) {
    let center = monitor.bounds.center();
    let frame = ScreenRect::new(center.x - 80, center.y - 48, 160, 96);
    let (backdrop, _surface) = solid_popup(
        ScreenRect::new(frame.x - 12, frame.y - 12, frame.w + 24, frame.h + 24),
        Color::from_rgb8(0x14, 0x3c, 0x80),
    );
    let under = backdrop.as_raw().unwrap();
    let point = POINT {
        x: center.x,
        y: center.y,
    };
    flush();
    assert_eq!(pixel(point.x, point.y), BACKDROP_PIXEL);

    // SAFETY: This query records the existing foreground HWND without changing focus.
    let foreground = unsafe { GetForegroundWindow() };
    let widget = WidgetWindow::create(spec(frame, true), Arc::new(Events::default())).unwrap();
    let hwnd = widget.hwnd().unwrap();
    flush();
    let dpi = window_dpi(hwnd).unwrap();
    println!(
        "Windows build {}, widget DPI {dpi}, verified initial frame {:?}",
        windows_build().unwrap(),
        window_frame(hwnd).unwrap()
    );
    assert_eq!(window_frame(hwnd).unwrap(), frame);
    assert_affinity(hwnd);
    assert_eq!(pixel(point.x, point.y), BACKDROP_PIXEL);
    // SAFETY: Both indices query style bits on the live test widget.
    let (style, exstyle) = unsafe {
        (
            GetWindowLongPtrW(hwnd, GWL_STYLE),
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE),
        )
    };
    let expected_style = (WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN).0;
    let expected_exstyle =
        (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP).0;
    assert_eq!((style as u32) & expected_style, expected_style);
    assert_eq!((exstyle as u32) & !WS_EX_WINDOWEDGE.0, expected_exstyle);

    assert_eq!(select_at(point), hwnd.0 as usize);
    sample_only_synthetic_pixels(hwnd);
    let sample = pixel(point.x, point.y);
    let corner = pixel(frame.x, frame.y);
    assert_eq!(corner, BACKDROP_PIXEL);
    let interior = ScreenRect::new(frame.x + 8, frame.y + 8, frame.w - 16, frame.h - 16);
    let captured = WindowsCapturer::new(PlatformCapabilities::default())
        .capture_region_once(monitor.id, interior)
        .unwrap();
    let expected = spec(frame, false)
        .initial_image
        .unwrap()
        .crop(&interior.to_local(frame.origin()))
        .unwrap();
    let differing_pixels = captured
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.data.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(captured.size, expected.size);
    assert_eq!(captured.data.len(), expected.data.len());
    assert_eq!(differing_pixels, 0);
    println!(
        "{} interior pixels matched, rounded corner {corner:#08x}",
        interior.area()
    );

    patch_opacity(&widget, 0.5);
    flush();
    let half = pixel(point.x, point.y);
    assert_ne!(half, sample);
    assert_ne!(half, BACKDROP_PIXEL);
    println!("Compositor opacity 100% {sample:#08x}, 50% {half:#08x}");
    patch_opacity(&widget, 1.0);
    flush();
    assert_eq!(pixel(point.x, point.y), sample);

    let resting_edge = std::array::from_fn::<_, 6, _>(|y| pixel(point.x, frame.y + y as i32));
    send(
        hwnd,
        WM_NCMOUSEMOVE,
        HTCAPTION as usize,
        mouse_point(point.x, point.y),
    );
    assert!(widget.view.borrow().hovered);
    flush();
    let hovered_edge = std::array::from_fn::<_, 6, _>(|y| pixel(point.x, frame.y + y as i32));
    println!("Top pixels before/after hover: {resting_edge:06x?} -> {hovered_edge:06x?}");
    assert_eq!(resting_edge[0], 0x0050dc);
    assert_eq!(hovered_edge[0], 0xff8d4c);
    assert_eq!(resting_edge[1..], hovered_edge[1..]);
    send(hwnd, WM_NCMOUSELEAVE, 0, 0);
    assert!(!widget.view.borrow().hovered);
    widget
        .apply_patch(WidgetPatch {
            health: Some(SourceHealth::PausedByUser),
            ..Default::default()
        })
        .unwrap();
    flush();
    assert_eq!(pixel(point.x, frame.y), 0x52b5f8);
    widget
        .apply_patch(WidgetPatch {
            health: Some(SourceHealth::Ok),
            ..Default::default()
        })
        .unwrap();

    capture_affinity::apply(hwnd).unwrap();
    patch_interaction(&widget, Interaction::ClickThrough);
    flush();
    let backend = widget.click_through.get().unwrap();
    assert_affinity(hwnd);
    let target = select_at(point);
    assert_eq!(pixel(point.x, point.y), BACKDROP_PIXEL);
    sample_only_synthetic_pixels(hwnd);
    let click_pixel = pixel(point.x, point.y);
    println!(
        "Click-through {backend:?}: hit selected backdrop {}, center {click_pixel:#08x}",
        target == under.0 as usize
    );
    assert_eq!(target, under.0 as usize);
    let expected = match backend {
        ClickThroughBackend::Layered => sample,
        ClickThroughBackend::EmptyRegion => BACKDROP_PIXEL,
    };
    assert_eq!(click_pixel, expected);
    // SAFETY: Query the live test window's extended style after enabling click-through.
    let exstyle = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let layered_flags = (WS_EX_LAYERED | WS_EX_TRANSPARENT).0;
    assert_eq!(
        exstyle & layered_flags,
        if backend == ClickThroughBackend::Layered {
            layered_flags
        } else {
            0
        }
    );
    assert_eq!(
        send(hwnd, WM_NCHITTEST, 0, mouse_point(point.x, point.y)),
        HTTRANSPARENT as isize
    );

    patch_interaction(&widget, Interaction::Normal);
    capture_affinity::apply(hwnd).unwrap();
    assert_affinity(hwnd);
    sample_only_synthetic_pixels(hwnd);
    assert_eq!(select_at(point), hwnd.0 as usize);
    assert_eq!(pixel(point.x, point.y), sample);
    // SAFETY: This query checks the foreground HWND without changing it.
    assert_eq!(unsafe { GetForegroundWindow() }, foreground);

    // Force the region path even when the layered style works on this Windows build.
    OwnedRegion::empty().unwrap().assign(hwnd).unwrap();
    widget
        .click_through
        .set(Some(ClickThroughBackend::EmptyRegion));
    widget.view.borrow_mut().interaction = Interaction::ClickThrough;
    flush();
    assert_eq!(select_at(point), under.0 as usize);
    assert_eq!(pixel(point.x, point.y), BACKDROP_PIXEL);
    assert_eq!(
        send(hwnd, WM_NCHITTEST, 0, mouse_point(point.x, point.y)),
        HTTRANSPARENT as isize
    );
    patch_interaction(&widget, Interaction::Normal);
    flush();
    assert_eq!(select_at(point), hwnd.0 as usize);
    assert_eq!(pixel(point.x, point.y), sample);
    println!("Forced empty region selected the lower window and removed widget pixels, and clearing it restored both.");
    capture_affinity::apply(hwnd).unwrap();
    drop(widget);

    let (clipped, mut surface) = solid_popup(frame, Color::from_rgb8(240, 100, 30));
    let hwnd = clipped.as_raw().unwrap();
    if windows_build().unwrap() >= 22_000 {
        // SAFETY: Set the documented corner preference for this live synthetic test window.
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                ptr::from_ref(&DWMWCP_DONOTROUND).cast(),
                size_of_val(&DWMWCP_DONOTROUND) as u32,
            )
        }
        .unwrap();
    }
    flush();
    let center_before = pixel(point.x, point.y);
    assert_eq!(pixel(frame.x, frame.y), center_before);
    surface
        .set_rounded_clip(4.0 * dpi_scale(window_dpi(hwnd).unwrap()))
        .unwrap();
    flush();
    assert_ne!(pixel(frame.x, frame.y), center_before);
    assert_eq!(pixel(point.x, point.y), center_before);
    println!("DirectComposition 4 DIP clip changed corner coverage with system rounding disabled.");
}
