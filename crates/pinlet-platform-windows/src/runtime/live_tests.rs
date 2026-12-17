use std::{rc::Rc, sync::Mutex, thread, time::Duration};

use pinlet_core::{
    config::AppConfig,
    geometry::{MonitorId, ScreenRect},
    image::CpuImage,
    widget::{LiveSource, WidgetId, WidgetMode, WidgetState},
};
use pinlet_platform::{
    overlay::WidgetWindowSpec, CaptureSource, CaptureStream, ScreenCapturer, StreamRequest,
    WidgetPatch, WindowOverlayEngine,
};
use pinlet_ui::{Color, Painter};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    Graphics::{Dwm::DwmFlush, Gdi::GetPixel},
    UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, SendMessageW, SetWindowDisplayAffinity, ShowWindow,
        WindowFromPoint, MSG, PBT_APMRESUMEAUTOMATIC, PM_REMOVE, SW_SHOWNA, WDA_EXCLUDEFROMCAPTURE,
        WDA_NONE, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASS_STYLES, WS_EX_NOACTIVATE,
        WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WTS_SESSION_LOCK,
        WTS_SESSION_UNLOCK,
    },
};

use crate::{
    gfx::{GfxDevice, WindowSurface},
    runtime::dpi::enable_per_monitor_v2,
    win_util::{
        raii::OwnedHdc,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
    },
};

use super::*;

const ID: WidgetId = WidgetId(1);
const SEED: [u8; 3] = [216, 41, 181];

struct DiscardEvents;

impl EventSink for DiscardEvents {
    fn send(&self, _: AppEvent) {}
}

#[derive(Default)]
struct StreamEvents(Mutex<Vec<AppEvent>>);

impl EventSink for StreamEvents {
    fn send(&self, event: AppEvent) {
        self.0.lock().unwrap().push(event);
    }
}

struct SourceWindow;

impl WindowProcedure for SourceWindow {
    fn message(&mut self, _: HWND, _: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        None
    }
}

struct Fixture {
    overlay: WindowsOverlay,
    hidden: HiddenWindow,
    hub: Arc<CaptureHub>,
    capturer: WindowsCapturer,
    source: WindowSurface,
    region: ScreenRect,
    monitor: MonitorId,
    widget_hwnd: HWND,
    events: Arc<StreamEvents>,
}

impl Fixture {
    fn open(backend: CaptureBackendPref) -> Self {
        enable_per_monitor_v2().unwrap();
        let desktop = enumerate_monitors().unwrap();
        let primary = desktop.primary().expect("requires a signed-in desktop");
        let center = primary.bounds.center();
        let region = ScreenRect::new(center.x - 56, center.y - 36, 112, 72);
        static SOURCE_CLASS: WindowClass =
            WindowClass::new("Pinlet.Live.Test.Source", WNDCLASS_STYLES(0));
        let window = Rc::new(
            SOURCE_CLASS
                .create(
                    WindowOptions {
                        title: "Pinlet live capture fixture",
                        frame: region,
                        style: WS_POPUP,
                        extended_style: WS_EX_TOPMOST
                            | WS_EX_TOOLWINDOW
                            | WS_EX_NOACTIVATE
                            | WS_EX_NOREDIRECTIONBITMAP,
                        owner: None,
                    },
                    SourceWindow,
                )
                .unwrap(),
        );
        let mut source = WindowSurface::new(
            Rc::clone(&window),
            GfxDevice::acquire().unwrap(),
            region.size(),
        )
        .unwrap();
        paint(&mut source, [42, 92, 35]);
        // SAFETY: The fixture owns this synthetic popup on the calling thread.
        let _ = unsafe { ShowWindow(window.as_raw().unwrap(), SW_SHOWNA) };

        let hidden = HiddenWindow::create().unwrap();
        let hub = Arc::new(CaptureHub::new(Some(Arc::new(WindowWaker::new(
            hidden.handles().unwrap().0,
        )))));
        let capturer = WindowsCapturer::with_hub(
            PlatformCapabilities::default(),
            backend,
            Arc::clone(&hub),
            Default::default(),
            None,
        );
        let mut overlay = WindowsOverlay::new(Arc::new(DiscardEvents));
        let mut state = WidgetState::from_selection(
            ID,
            region,
            WidgetMode::Live(LiveSource::ScreenRegion {
                monitor: primary.id,
                rect: region,
            }),
            &AppConfig::default().widget,
            0,
        );
        // An overlap with a different position and size would feed the widget back
        // into only part of the crop if the compositor included it.
        state.frame = ScreenRect::new(region.x + 13, region.y + 9, 83, 54);
        let mut seed = CpuImage::new_zeroed(region.size());
        for pixel in seed.data.as_chunks_mut::<4>().0 {
            *pixel = bgra(SEED);
        }
        overlay
            .create_widget(WidgetWindowSpec {
                state,
                initial_image: Some(seed),
                wheel_opacity_step: 0.05,
            })
            .unwrap();
        flush();
        // SAFETY: This geometry query uses the middle of our on-screen test windows.
        let widget_hwnd = unsafe {
            WindowFromPoint(POINT {
                x: center.x,
                y: center.y,
            })
        };
        assert!(!widget_hwnd.is_invalid() && Some(widget_hwnd) != window.as_raw());
        assert_view_pixel(widget_hwnd, region, SEED);
        Self {
            overlay,
            hidden,
            hub,
            capturer,
            source,
            region,
            monitor: primary.id,
            widget_hwnd,
            events: Arc::default(),
        }
    }

    fn subscribe(&self, id: WidgetId, fps: u8) -> Box<dyn CaptureStream> {
        self.capturer
            .start_stream(
                StreamRequest {
                    id: StreamId(id.0),
                    source: CaptureSource::ScreenRegion {
                        monitor: self.monitor,
                        rect: self.region,
                    },
                    max_fps: fps,
                    include_cursor: false,
                },
                self.events.clone(),
            )
            .unwrap()
    }

    fn pump(&self) -> usize {
        let mut count = 0;
        dispatch_messages();
        while let Some(signal) = self.hidden.next_signal() {
            if let Signal::Frame(id) = signal {
                if let Some(texture) = self.hub.take_frame(id) {
                    self.overlay.present_live_frame(id, texture);
                }
                count += usize::from(id == StreamId(ID.0));
            }
        }
        count
    }

    fn wait_for_frame(&mut self, rgb: [u8; 3]) {
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if self.pump() != 0 && self.has_pixels(rgb) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!(
            "No frame matched {rgb:?}. GPU copies: {}. Stream status: {:?}",
            self.hub.dxgi_copies(),
            self.events.0.lock().unwrap()
        );
    }

    fn expect_unchanged(&mut self, rgb: [u8; 3]) {
        let deadline = Instant::now() + Duration::from_millis(420);
        while Instant::now() < deadline {
            assert_eq!(
                self.pump(),
                0,
                "an inactive widget received an automatic frame"
            );
            thread::sleep(Duration::from_millis(10));
        }
        assert!(self.has_pixels(rgb));
    }

    fn has_pixels(&mut self, rgb: [u8; 3]) -> bool {
        let pixels = self.overlay.read_widget_image(ID).unwrap();
        pixels.size == self.region.size()
            && pixels
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == bgra(rgb))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.hub.shutdown();
        self.overlay.destroy_widget(ID);
    }
}

fn bgra([r, g, b]: [u8; 3]) -> [u8; 4] {
    [b, g, r, 255]
}

fn paint(surface: &mut WindowSurface, [r, g, b]: [u8; 3]) {
    let mut draw = surface.begin_draw().unwrap();
    draw.painter().clear(Color::from_rgb8(r, g, b));
    draw.end_draw().unwrap();
    surface.present().unwrap();
    flush();
}

fn flush() {
    // SAFETY: Synchronizes desktop composition without any borrowed native pointers.
    unsafe { DwmFlush() }.unwrap();
}

fn assert_view_pixel(hwnd: HWND, region: ScreenRect, [r, g, b]: [u8; 3]) {
    // SAFETY: The current thread owns hwnd and the fixture shows only synthetic pixels.
    unsafe { SetWindowDisplayAffinity(hwnd, WDA_NONE) }.unwrap();
    flush();
    let dc = OwnedHdc::screen().unwrap();
    let point = region.center();
    // SAFETY: This samples the center of the fixture with a live screen DC.
    let sampled = unsafe { GetPixel(dc.as_raw(), point.x, point.y) }.0;
    // SAFETY: Restore exclusion on the same owned window before any stream captures.
    unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) }.unwrap();
    flush();
    assert_eq!(sampled, u32::from_le_bytes([r, g, b, 0]));
}

fn dispatch_messages() {
    let mut message = MSG::default();
    // SAFETY: This drains only the test thread's queue into a writable MSG.
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        // SAFETY: PeekMessageW filled the message for dispatch on this UI thread.
        unsafe { DispatchMessageW(&message) };
    }
}

#[test]
#[ignore = "renders and samples synthetic windows on the signed-in DXGI desktop"]
fn native_live_selfcapture_dxgi() {
    assert!(
        !prefers_gdi(CaptureBackendPref::Auto),
        "unset PINLET_FORCE_GDI"
    );
    let mut fixture = Fixture::open(CaptureBackendPref::Auto);
    let mut stream = fixture.subscribe(ID, 10);
    let sibling = fixture.subscribe(WidgetId(2), 10);
    let colors = [[54, 102, 188], [207, 57, 77], [26, 143, 222]];
    for color in colors {
        paint(&mut fixture.source, color);
        fixture.wait_for_frame(color);
    }
    assert!(fixture.hub.dxgi_copies() >= colors.len());
    assert_eq!(fixture.hub.worker_count(), 1);

    stream.set_paused(true);
    fixture.pump();
    let changed = [170, 181, 39];
    paint(&mut fixture.source, changed);
    fixture.expect_unchanged(colors[2]);
    fixture.hub.set_widget_menu_open(true);
    stream.request_refresh();
    fixture.hub.set_widget_menu_open(false);
    fixture.wait_for_frame(changed);

    stream.stop();
    fixture.overlay.apply_patch(
        ID,
        WidgetPatch {
            mode_snapshot_freeze: true,
            ..Default::default()
        },
    );
    paint(&mut fixture.source, colors[0]);
    fixture.expect_unchanged(changed);
    assert_view_pixel(fixture.widget_hwnd, fixture.region, changed);
    assert_eq!(fixture.hub.worker_count(), 1);
    let unsubscribed = Instant::now();
    sibling.stop();
    assert_eq!(fixture.hub.worker_count(), 1);
    let deadline = Instant::now() + Duration::from_secs(4);
    while fixture.hub.worker_count() != 0 && Instant::now() < deadline {
        fixture.pump();
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(fixture.hub.worker_count(), 0);
    let elapsed = unsubscribed.elapsed();
    assert!(elapsed >= Duration::from_millis(1_950));
    println!("DXGI rendered three uncontaminated crops, paused, refreshed, and froze. The shared worker exited in {elapsed:?}");
}

#[test]
#[ignore = "renders and samples synthetic windows using the live BitBlt fallback"]
fn native_live_selfcapture_gdi() {
    let mut fixture = Fixture::open(CaptureBackendPref::GdiPolling);
    let mut stream = fixture.subscribe(ID, 0);
    let color = [218, 151, 39];
    paint(&mut fixture.source, color);
    fixture.expect_unchanged(SEED);
    stream.request_refresh();
    fixture.wait_for_frame(color);
    let other = [17, 151, 216];
    paint(&mut fixture.source, other);
    fixture.expect_unchanged(color);
    stream.request_refresh();
    fixture.wait_for_frame(other);
    stream.stop();
    assert_eq!(fixture.hub.dxgi_copies(), 0);
    assert_view_pixel(fixture.widget_hwnd, fixture.region, other);
    println!("GDI delivered a single uncontaminated crop per manual refresh");
}

#[test]
#[ignore = "replaces the GPU device and composition surface on the signed-in desktop"]
fn native_live_device_rebuild() {
    let mut fixture = Fixture::open(CaptureBackendPref::GdiPolling);
    let old_device = GfxDevice::acquire().unwrap();
    let mut stream = fixture.subscribe(ID, 0);
    let first = [106, 93, 11];
    paint(&mut fixture.source, first);
    stream.request_refresh();
    fixture.wait_for_frame(first);
    let cached_image = fixture.overlay.read_widget_image(ID).unwrap();

    fixture.hub.simulate_device_loss(&old_device);
    dispatch_messages();
    assert!(std::iter::from_fn(|| fixture.hidden.next_signal())
        .any(|signal| matches!(signal, Signal::RebuildGfx)));
    let new_device = fixture.hub.rebuild_lost_device().unwrap().unwrap();
    assert!(!Arc::ptr_eq(&old_device, &new_device));
    fixture.overlay.rebuild_graphics(&new_device);
    assert!(fixture.overlay.read_widget_image(ID).is_err());
    fixture
        .overlay
        .restore_cached_frame(ID, &cached_image)
        .unwrap();
    fixture.expect_unchanged(first);
    assert_view_pixel(fixture.widget_hwnd, fixture.region, first);

    let second = [46, 76, 212];
    paint(&mut fixture.source, second);
    stream.request_refresh();
    fixture.wait_for_frame(second);
    fixture
        .overlay
        .restore_cached_frame(ID, &cached_image)
        .unwrap();
    assert!(
        fixture.has_pixels(second),
        "late cache read replaced a new live frame"
    );
    stream.stop();
    assert_view_pixel(fixture.widget_hwnd, fixture.region, second);
    println!("A synthetic device-loss request rebuilt the swap chain, restored cached pixels, and rebound the current Live texture");
}

#[test]
fn native_resume_and_session_messages_share_the_restart_path() {
    let hidden = HiddenWindow::create().unwrap();
    let (_, broadcast) = hidden.handles().unwrap();
    while hidden.next_signal().is_some() {}
    let send = |message, param| {
        // SAFETY: These test messages contain no pointers and target our live window.
        unsafe { SendMessageW(broadcast, message, Some(WPARAM(param as usize)), None) }
    };
    assert_eq!(send(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC).0, 1);
    assert!(matches!(hidden.next_signal(), Some(Signal::RestartCapture)));
    send(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK);
    assert!(hidden.next_signal().is_none());
    send(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK);
    assert!(matches!(hidden.next_signal(), Some(Signal::RestartCapture)));
}
