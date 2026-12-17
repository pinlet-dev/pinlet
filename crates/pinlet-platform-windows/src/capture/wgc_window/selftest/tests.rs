use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use pinlet_core::{
    controller::{AppEvent, StreamStatus},
    image::CpuImage,
    widget::WindowToken,
};
use pinlet_platform::{CaptureError, CaptureSource, EventSink, StreamId, StreamRequest};
use windows::Win32::{
    Foundation::{COLORREF, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Dwm::DwmFlush,
        Gdi::{
            BeginPaint, ClientToScreen, CreateSolidBrush, DeleteObject, EndPaint, FillRect,
            InvalidateRect, UpdateWindow, PAINTSTRUCT,
        },
    },
    UI::WindowsAndMessaging::{
        DispatchMessageW, GetClientRect, PeekMessageW, SetWindowPos, ShowWindow, MSG, PM_REMOVE,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SW_MINIMIZE, SW_RESTORE, SW_SHOWNOACTIVATE,
        WM_PAINT, WNDCLASS_STYLES, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP,
    },
};

use super::super::WindowCaptures;
use super::{measure, wgc_access, window_bounds, window_dpi, Result, ScreenRect, WinRtScope, HWND};
use crate::{
    capture::gdi_poll,
    monitors::enumerate_monitors,
    runtime::dpi::enable_per_monitor_v2,
    win_util::{
        raii::OwnedHwnd,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
    },
};

const LEFT: [u8; 3] = [25, 110, 234];
const RIGHT: [u8; 3] = [219, 46, 103];
const UPDATED: [u8; 3] = [22, 178, 51];
const RESIZED: [u8; 3] = [185, 69, 15];

#[derive(Default)]
struct Events(Mutex<Vec<StreamStatus>>);

impl EventSink for Events {
    fn send(&self, event: AppEvent) {
        if let AppEvent::Stream { status, .. } = event {
            self.0.lock().unwrap().push(status);
        }
    }
}

impl Events {
    fn observed(&self, expected: StreamStatus) -> bool {
        let statuses = self.0.lock().unwrap();
        assert!(
            !statuses
                .iter()
                .any(|status| matches!(status, StreamStatus::Fatal { .. })),
            "{statuses:?}"
        );
        statuses.contains(&expected)
    }
}

struct Pattern(Rc<Cell<[[u8; 3]; 2]>>);

impl WindowProcedure for Pattern {
    fn message(&mut self, hwnd: HWND, message: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        if message != WM_PAINT {
            return None;
        }
        let mut painting = PAINTSTRUCT::default();
        let mut bounds = RECT::default();
        // SAFETY: The fixture owns the HWND on this thread. The paint context and
        // client rectangle point at local output buffers, and each brush is released.
        unsafe {
            let dc = BeginPaint(hwnd, &mut painting);
            if GetClientRect(hwnd, &mut bounds).is_ok() {
                let middle = (bounds.left + bounds.right) / 2;
                for (rect, [r, g, b]) in [
                    RECT {
                        right: middle,
                        ..bounds
                    },
                    RECT {
                        left: middle,
                        ..bounds
                    },
                ]
                .into_iter()
                .zip(self.0.get())
                {
                    let brush = CreateSolidBrush(COLORREF(u32::from_le_bytes([r, g, b, 0])));
                    FillRect(dc, &rect, brush);
                    let _ = DeleteObject(brush.into());
                }
            }
            let _ = EndPaint(hwnd, &painting);
        }
        Some(LRESULT(0))
    }
}

fn fixture(
    frame: ScreenRect,
    frame_style: bool,
    pattern: Rc<Cell<[[u8; 3]; 2]>>,
) -> Result<OwnedHwnd> {
    static CLASS: WindowClass = WindowClass::new("Pinlet.Test.Wgc", WNDCLASS_STYLES(0));
    let window = CLASS.create(
        WindowOptions {
            title: "Pinlet synthetic WGC source",
            frame,
            style: if frame_style {
                WS_OVERLAPPEDWINDOW
            } else {
                WS_POPUP
            },
            extended_style: WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            owner: None,
        },
        Pattern(pattern),
    )?;
    // SAFETY: This only shows the fixture's own HWND on the test thread.
    let _ = unsafe { ShowWindow(window.as_raw().unwrap(), SW_SHOWNOACTIVATE) };
    repaint(window.as_raw().unwrap())?;
    Ok(window)
}

fn repaint(hwnd: HWND) -> Result<()> {
    // SAFETY: All window updates target the fixture's live HWND. DwmFlush takes no pointers.
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
        let _ = UpdateWindow(hwnd);
        DwmFlush()
    }
}

fn wait_for<T>(description: &str, mut probe: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let mut msg = MSG::default();
        // SAFETY: The fixture owns this thread's message queue and the output MSG.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        if let Some(value) = probe() {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "Timed out waiting for {description}"
        );
        thread::sleep(Duration::from_millis(15));
    }
}

fn rgb(image: &CpuImage, offset: usize) -> [u8; 3] {
    [
        image.data[offset + 2],
        image.data[offset + 1],
        image.data[offset],
    ]
}

fn request(hwnd: HWND, crop: ScreenRect) -> StreamRequest {
    StreamRequest {
        id: StreamId(1),
        source: CaptureSource::Window {
            window: WindowToken(hwnd.0 as usize as u64),
            crop,
        },
        max_fps: 30,
        include_cursor: false,
    }
}

#[test]
fn unavailable_permission_rejects_wgc_before_trying_to_open_a_window() {
    let captures = WindowCaptures::default();
    assert!(matches!(
        captures.subscribe(
            request(HWND::default(), ScreenRect::new(0, 0, 1, 1)),
            Arc::new(Events::default())
        ),
        Err(CaptureError::Unsupported(_))
    ));
}

#[test]
fn failed_border_setting_disables_subsequent_window_capture_requests() {
    let captures = WindowCaptures::default();
    captures.set_permitted(true);
    captures.revoke(&windows::core::Error::from_hresult(
        windows::Win32::Foundation::E_ACCESSDENIED,
    ));
    assert!(!captures.is_permitted());
    assert!(captures.take_revocation().is_some());
    assert!(matches!(
        captures.subscribe(
            request(HWND::default(), ScreenRect::new(0, 0, 1, 1)),
            Arc::new(Events::default())
        ),
        Err(CaptureError::Unsupported(_))
    ));
}

#[test]
#[ignore = "shows synthetic windows on an interactive Windows 11 desktop"]
fn native_wgc_calibration_lifecycle_and_occlusion() -> Result<()> {
    enable_per_monitor_v2()?;
    let access = wgc_access::probe(super::os_version::windows_build()?);
    assert!(access.is_ok(), "WGC authorization probe: {access:?}");
    let _apartment = WinRtScope::sta()?;
    let desktop = enumerate_monitors().unwrap();
    let center = desktop.primary().unwrap().work_area.center();
    let frame = ScreenRect::new(center.x - 230, center.y - 155, 460, 310);
    let palette = Rc::new(Cell::new([LEFT, RIGHT]));
    let source = fixture(frame, true, Rc::clone(&palette))?;
    let hwnd = source.as_raw().unwrap();
    let measured = measure(hwnd)?;
    let (visible, outer) = window_bounds(hwnd)?;
    println!(
        "dpi={:?} extended={visible:?} outer={outer:?} item={:?} content={:?} crop={:?}",
        window_dpi(hwnd),
        measured.item_size,
        measured.content_size,
        measured.visible_crop
    );

    let mut client = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: The fixture HWND is live and both client geometry outputs are writable.
    unsafe {
        GetClientRect(hwnd, &mut client)?;
        assert!(ClientToScreen(hwnd, &mut origin).as_bool());
    }
    let region = ScreenRect::new(origin.x + client.right / 2 - 36, origin.y + 32, 72, 48);
    let expected = gdi_poll::capture(region)?;
    assert_eq!(rgb(&expected, 0), LEFT);
    assert_eq!(rgb(&expected, 71 * 4), RIGHT);
    let captures = WindowCaptures::default();
    captures.set_permitted(true);
    let events = Arc::new(Events::default());
    let mut stream = captures
        .subscribe(
            request(hwnd, region.to_local(visible.origin())),
            events.clone(),
        )
        .unwrap();
    let sample = || {
        captures.tick(Instant::now());
        captures
            .take_frame(StreamId(1))
            .map(|frame| frame.readback().unwrap())
    };
    let first = wait_for("the calibrated WGC crop", sample);
    assert_eq!(first.size, expected.size);
    let different = first
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.data.as_chunks::<4>().0)
        .filter(|(actual, reference)| actual[..3] != reference[..3])
        .count();
    assert_eq!(
        different, 0,
        "the crop must match the two-color physical pixel reference"
    );
    println!(
        "Static RGB pixel diff: {different} of {}",
        first.size.area()
    );

    let occluder = fixture(frame, false, Rc::new(Cell::new([[70, 70, 70]; 2])))?;
    palette.set([UPDATED, RIGHT]);
    repaint(hwnd)?;
    let under_cover = wait_for("the updated source beneath the occluder", || {
        sample().filter(|image| rgb(image, 0) == UPDATED)
    });
    assert_eq!(rgb(&gdi_poll::capture(region)?, 0), [70, 70, 70]);
    assert_eq!(rgb(&under_cover, 71 * 4), RIGHT);
    drop(occluder);

    stream.set_max_fps(0);
    stream.request_refresh();
    assert_eq!(
        wait_for("one manual refresh of static content", sample).data,
        under_cover.data
    );
    stream.set_max_fps(30);

    // SAFETY: This minimizes only the fixture's own top-level window.
    let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
    wait_for("SourceMinimized", || {
        let next = sample();
        assert!(next.is_none_or(|frame| frame.data == under_cover.data));
        events.observed(StreamStatus::SourceMinimized).then_some(())
    });
    // SAFETY: The HWND is our fixture. The size is valid and position and Z order stay unchanged.
    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            540,
            360,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
    }
    palette.set([RESIZED, RIGHT]);
    repaint(hwnd)?;
    let after_resize = wait_for(
        "SourceRestored and new pixels after the pool resize",
        || {
            let restored = events.observed(StreamStatus::SourceRestored);
            sample().filter(|image| restored && rgb(image, 0) == RESIZED)
        },
    );
    assert_eq!(rgb(&after_resize, 71 * 4), RESIZED);
    drop(source);
    wait_for("SourceClosed", || {
        captures.tick(Instant::now());
        events.observed(StreamStatus::SourceClosed).then_some(())
    });
    stream.stop();
    println!("Occlusion updates, manual refresh, minimize, restore, frame-pool resize and source close passed");
    Ok(())
}
