use std::{
    cell::{Cell, RefCell},
    sync::Mutex,
};

use pinlet_core::{
    geometry::{MonitorId, ScreenRect, VirtualDesktop},
    image::CpuImage,
    widget::WindowToken,
};
use pinlet_platform::{CaptureSource, PlatformCapabilities, StreamId};

use super::*;

const WIDGET: WidgetId = WidgetId(6);

#[derive(PartialEq, Debug)]
enum Operation {
    Start(u8),
    Pause(bool),
    Fps(u8),
    Refresh,
    Stop,
}

#[derive(Default)]
struct RecordingCapturer {
    operations: Arc<Mutex<Vec<Operation>>>,
    sinks: RefCell<Vec<Arc<dyn EventSink>>>,
    removed: Cell<bool>,
}

impl ScreenCapturer for RecordingCapturer {
    fn capabilities(&self) -> PlatformCapabilities {
        PlatformCapabilities::default()
    }

    fn enumerate_monitors(&self) -> Result<VirtualDesktop, CaptureError> {
        Ok(VirtualDesktop::default())
    }

    fn capture_all_monitors_once(&self) -> Result<Vec<(MonitorId, CpuImage)>, CaptureError> {
        Err(CaptureError::Unsupported("test fixture".into()))
    }

    fn capture_region_once(&self, _: MonitorId, _: ScreenRect) -> Result<CpuImage, CaptureError> {
        Err(CaptureError::Unsupported("test fixture".into()))
    }

    fn start_stream(
        &self,
        request: StreamRequest,
        sink: Arc<dyn EventSink>,
    ) -> Result<Box<dyn CaptureStream>, CaptureError> {
        self.operations
            .lock()
            .unwrap()
            .push(Operation::Start(request.max_fps));
        if self.removed.get() {
            return Err(CaptureError::DeviceRemoved);
        }
        self.sinks.borrow_mut().push(sink);
        Ok(Box::new(RecordingStream(
            request.id,
            self.operations.clone(),
        )))
    }
}

struct RecordingStream(StreamId, Arc<Mutex<Vec<Operation>>>);

impl CaptureStream for RecordingStream {
    fn id(&self) -> StreamId {
        self.0
    }
    fn set_max_fps(&mut self, fps: u8) {
        self.1.lock().unwrap().push(Operation::Fps(fps));
    }
    fn set_paused(&mut self, paused: bool) {
        self.1.lock().unwrap().push(Operation::Pause(paused));
    }
    fn request_refresh(&mut self) {
        self.1.lock().unwrap().push(Operation::Refresh);
    }
    fn update_source(&mut self, _: CaptureSource) -> Result<(), CaptureError> {
        Ok(())
    }
    fn stop(self: Box<Self>) {
        self.1.lock().unwrap().push(Operation::Stop);
    }
}

struct Wake;

impl UiWaker for Wake {
    fn wake(&self) {}
}

fn request() -> StreamRequest {
    StreamRequest {
        id: StreamId(WIDGET.0),
        source: CaptureSource::ScreenRegion {
            monitor: MonitorId(2),
            rect: ScreenRect::new(-30, 10, 20, 10),
        },
        max_fps: 10,
        include_cursor: false,
    }
}

#[test]
fn stop_retires_queued_status_and_new_controls_reach_the_current_stream() {
    let capturer = RecordingCapturer::default();
    let mut streams = Streams::new(Arc::new(Wake));
    streams.start(WIDGET, request(), &capturer);
    let event = |status| AppEvent::Stream { id: WIDGET, status };
    let first = capturer.sinks.borrow()[0].clone();
    first.send(event(StreamStatus::Fatal {
        reason: "old subscription".into(),
    }));
    streams.start(WIDGET, request(), &capturer);
    capturer.sinks.borrow()[1].send(event(StreamStatus::Started));
    assert!(matches!(
        streams.next_status(),
        Some(AppEvent::Stream {
            status: StreamStatus::Started,
            ..
        })
    ));
    first.send(event(StreamStatus::Recovering {
        reason: "retired".into(),
    }));
    assert!(streams.next_status().is_none());
    streams.update(WIDGET, Some(5), Some(true));
    streams.refresh(WIDGET);
    streams.stop_all();
    assert_eq!(
        *capturer.operations.lock().unwrap(),
        [
            Operation::Start(10),
            Operation::Stop,
            Operation::Start(10),
            Operation::Pause(true),
            Operation::Fps(5),
            Operation::Refresh,
            Operation::Stop
        ]
    );
}

#[test]
fn retry_on_the_new_device_keeps_pause_and_an_explicit_refresh() {
    let capturer = RecordingCapturer::default();
    let mut streams = Streams::new(Arc::new(Wake));
    capturer.removed.set(true);
    streams.start(WIDGET, request(), &capturer);
    assert!(matches!(
        streams.next_status(),
        Some(AppEvent::Stream {
            status: StreamStatus::Recovering { .. },
            ..
        })
    ));
    streams.update(WIDGET, Some(5), Some(true));
    streams.refresh(WIDGET);
    capturer.removed.set(false);
    streams.retry_after_rebuild(&capturer);
    assert_eq!(
        *capturer.operations.lock().unwrap(),
        [
            Operation::Start(10),
            Operation::Start(0),
            Operation::Pause(true),
            Operation::Fps(5),
            Operation::Refresh
        ]
    );
}

#[test]
fn only_restored_window_streams_wait_for_the_access_probe() {
    let capturer = RecordingCapturer::default();
    let mut streams = Streams::new(Arc::new(Wake));
    streams.defer_window_capture();
    let window = CaptureSource::Window {
        window: WindowToken(12),
        crop: ScreenRect::new(0, 0, 20, 10),
    };
    streams.start(
        WIDGET,
        StreamRequest {
            source: window.clone(),
            ..request()
        },
        &capturer,
    );
    streams.update(WIDGET, Some(5), Some(true));
    streams.refresh(WIDGET);
    let closed = WidgetId(WIDGET.0 + 1);
    streams.start(
        closed,
        StreamRequest {
            source: window,
            id: StreamId(closed.0),
            ..request()
        },
        &capturer,
    );
    streams.stop(closed);
    let screen = WidgetId(WIDGET.0 + 2);
    streams.start(
        screen,
        StreamRequest {
            id: StreamId(screen.0),
            ..request()
        },
        &capturer,
    );
    streams.retry_after_rebuild(&capturer);
    assert_eq!(*capturer.operations.lock().unwrap(), [Operation::Start(10)]);
    streams.complete_window_capture_probe(&capturer);
    streams.complete_window_capture_probe(&capturer);
    assert_eq!(
        *capturer.operations.lock().unwrap(),
        [
            Operation::Start(10),
            Operation::Start(0),
            Operation::Pause(true),
            Operation::Fps(5),
            Operation::Refresh,
        ]
    );
}
