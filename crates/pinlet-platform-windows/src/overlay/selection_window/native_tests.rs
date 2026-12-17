use pinlet_core::geometry::{PhysSize, VirtualDesktop};
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState, VK_CONTROL, VK_SHIFT},
        WindowsAndMessaging::{
            GetWindowDisplayAffinity, SendMessageW, WDA_EXCLUDEFROMCAPTURE, WM_KILLFOCUS,
            WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
        },
    },
};

use super::*;
use crate::{
    runtime::{dpi::enable_per_monitor_v2, memtrim},
    win_util::wndclass::WindowProcedure,
};

fn monitor(bounds: ScreenRect) -> MonitorInfo {
    MonitorInfo {
        id: MonitorId(2),
        name: "Selection fixture".into(),
        bounds,
        work_area: bounds,
        dpi: 96,
        scale: 1.0,
        is_primary: true,
        refresh_hz: 60.0,
    }
}

#[test]
fn crop_uses_signed_monitor_origin_and_exclusive_edges() {
    let monitor = ScreenRect::new(-7, -5, 3, 2);
    let image = CpuImage {
        size: PhysSize::new(3, 2),
        stride: 12,
        data: (0..24).collect(),
    };
    let rect = crop_rect(ScreenRect::new(-6, -4, 2, 1), monitor).unwrap();
    assert_eq!(rect, ScreenRect::new(1, 1, 2, 1));
    assert_eq!(
        image.crop(&rect).unwrap().data,
        (16..24).collect::<Vec<u8>>()
    );
    assert!(crop_rect(ScreenRect::new(-6, -4, 3, 1), monitor).is_none());
    assert!(crop_rect(ScreenRect::new(-6, -4, 2, 0), monitor).is_none());
}

#[test]
fn focus_cancel_respects_grace_and_transfers_between_overlay_windows() {
    let next = HWND(2usize as *mut _);
    let input = Rc::new(RefCell::new(InputState {
        shown_at: Some(Instant::now()),
        windows: vec![next],
        ..InputState::default()
    }));
    let mut procedure = SelectionProcedure {
        monitor: monitor(ScreenRect::new(0, 0, 100, 100)),
        input: Rc::clone(&input),
        min_selection_px: 8,
        crosshair: HCURSOR::default(),
    };
    procedure.message(HWND::default(), WM_KILLFOCUS, WPARAM(0), LPARAM(0));
    assert!(input.borrow().end.is_none());
    input.borrow_mut().shown_at = Some(Instant::now() - FOCUS_GRACE);
    procedure.message(
        HWND::default(),
        WM_KILLFOCUS,
        WPARAM(next.0 as usize),
        LPARAM(0),
    );
    assert!(input.borrow().end.is_none());
    procedure.message(HWND::default(), WM_KILLFOCUS, WPARAM(0), LPARAM(0));
    assert!(matches!(input.borrow().end, Some(SelectionEnd::Cancelled)));
}

#[test]
#[ignore = "creates an off-screen composition popup on a Windows desktop"]
fn native_selection_smoke() -> Result<(), Box<dyn std::error::Error>> {
    enable_per_monitor_v2().map_err(|error| error.to_string())?;
    let desktop = crate::monitors::enumerate_monitors()?.bounds();
    let bounds = ScreenRect::new(desktop.x - 128, desktop.y - 128, 96, 64);
    let mut image = CpuImage::new_zeroed(bounds.size());
    for (index, pixel) in image.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *pixel = [(index % 251) as u8, (index / 251) as u8, 170, 255];
    }
    let gpu = GfxDevice::acquire().map_err(|error| error.to_string())?;
    let weak = Arc::downgrade(&gpu);
    let mut session = SelectionSession::open(SelectionRequest {
        desktop: VirtualDesktop {
            monitors: vec![monitor(bounds)],
        },
        frozen: vec![(MonitorId(2), image.clone())],
        windows: Vec::new(),
        accent: [76, 141, 255],
        min_selection_px: 8,
        purpose: SelectionPurpose::Capture,
    })?;
    drop(gpu);
    let hwnd = session.windows[0].hwnd()?;
    let mut affinity = 0;
    // SAFETY: The live test popup belongs to this thread and the affinity output is writable.
    unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) }.map_err(|error| error.to_string())?;
    assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE.0);
    send_mouse(hwnd, WM_LBUTTONDOWN, 5, 7);
    send_mouse(hwnd, WM_LBUTTONUP, 8, 8);
    assert!(
        session.poll().is_none(),
        "a small drag should keep the session open"
    );
    assert!(session.input.borrow().view.has_started_drag);
    send_mouse(hwnd, WM_LBUTTONDOWN, 40, 35);
    send_mouse(hwnd, WM_MOUSEMOVE, -6, 11);
    assert!(
        session.poll().is_none(),
        "rendering the cutout and HUD should succeed"
    );
    let _keys = TestKeys::ctrl_shift()?;
    send_mouse(hwnd, WM_LBUTTONUP, -6, 10);
    let end = session.poll().ok_or("No selection completion")?;
    let (outcome, crop, _) = session.finish(end);
    let crop = crop.ok_or("Expected a frozen crop")?;
    assert_eq!(crop.rect, ScreenRect::new(bounds.x, bounds.y + 10, 40, 25));
    assert_eq!(
        crop.image.data,
        image.crop(&ScreenRect::new(0, 10, 40, 25))?.data
    );
    assert!(
        matches!(outcome, SelectionOutcome::StaticPin { modifiers, .. } if modifiers == (Modifiers::CTRL | Modifiers::SHIFT))
    );
    assert!(
        weak.upgrade().is_none(),
        "selection kept the shared graphics device alive"
    );
    memtrim::trim().map_err(|error| error.to_string())?;
    println!(
        "Off-screen selection rendered and returned the exact frozen crop after a Ctrl+Shift drag"
    );
    Ok(())
}

fn send_mouse(window: HWND, message: u32, x: i16, y: i16) {
    let position = (u32::from(y as u16) << 16) | u32::from(x as u16);
    // SAFETY: The test owns this live popup on this thread and mouse messages carry value data.
    unsafe {
        SendMessageW(
            window,
            message,
            Some(WPARAM(0)),
            Some(LPARAM(position as isize)),
        )
    };
}

struct TestKeys([u8; 256]);

impl TestKeys {
    fn ctrl_shift() -> Result<Self, String> {
        let mut old = [0; 256];
        // SAFETY: The output is writable. The keyboard state belongs to this test thread's queue.
        unsafe { GetKeyboardState(&mut old) }.map_err(|error| error.to_string())?;
        let mut keys = old;
        keys[usize::from(VK_CONTROL.0)] |= 0x80;
        keys[usize::from(VK_SHIFT.0)] |= 0x80;
        // SAFETY: The state is live for the call and applies only to this test thread's queue.
        unsafe { SetKeyboardState(&keys) }.map_err(|error| error.to_string())?;
        Ok(Self(old))
    }
}

impl Drop for TestKeys {
    fn drop(&mut self) {
        // SAFETY: This restores the live test thread queue's saved keyboard state.
        let _ = unsafe { SetKeyboardState(&self.0) };
    }
}
