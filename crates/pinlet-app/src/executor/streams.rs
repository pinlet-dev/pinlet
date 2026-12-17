use std::{
    collections::HashMap,
    sync::{mpsc, Arc, Weak},
};

use pinlet_core::{controller::StreamStatus, widget::WidgetId};
use pinlet_platform::{
    AppEvent, CaptureError, CaptureSource, CaptureStream, EventSink, ScreenCapturer, StreamRequest,
    UiWaker,
};

struct Subscription {
    active: Arc<()>,
    stream: Stream,
}

enum Stream {
    Active(Box<dyn CaptureStream>),
    Pending {
        waiting_for: WaitingFor,
        request: StreamRequest,
        paused: bool,
        refresh: bool,
    },
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WaitingFor {
    Device,
    WindowCaptureAccess,
}

type Status = (Weak<()>, AppEvent);

/// Only the UI thread owns stream handles. Each queued status carries a weak
/// reference to its subscription, so restarting the same ID retires old events.
pub(super) struct Streams {
    active: HashMap<WidgetId, Subscription>,
    send: mpsc::Sender<Status>,
    receive: mpsc::Receiver<Status>,
    waker: Arc<dyn UiWaker>,
    window_capture_pending: bool,
}

impl Streams {
    pub(super) fn new(waker: Arc<dyn UiWaker>) -> Self {
        let (send, receive) = mpsc::channel();
        Self {
            active: HashMap::new(),
            send,
            receive,
            waker,
            window_capture_pending: false,
        }
    }

    pub(super) fn defer_window_capture(&mut self) {
        self.window_capture_pending = true;
    }

    pub(super) fn complete_window_capture_probe(&mut self, capturer: &dyn ScreenCapturer) {
        if std::mem::take(&mut self.window_capture_pending) {
            self.retry_pending(WaitingFor::WindowCaptureAccess, capturer);
        }
    }

    pub(super) fn start(
        &mut self,
        id: WidgetId,
        request: StreamRequest,
        capturer: &dyn ScreenCapturer,
    ) {
        self.stop(id);
        let active = Arc::new(());
        let stream = if self.window_capture_pending
            && matches!(request.source, CaptureSource::Window { .. })
        {
            Stream::Pending {
                waiting_for: WaitingFor::WindowCaptureAccess,
                request,
                paused: false,
                refresh: false,
            }
        } else {
            self.start_capture(id, request, capturer, &active)
        };
        self.active.insert(id, Subscription { active, stream });
    }

    fn start_capture(
        &self,
        id: WidgetId,
        request: StreamRequest,
        capturer: &dyn ScreenCapturer,
        active: &Arc<()>,
    ) -> Stream {
        let sink = Arc::new(StatusSink {
            active: Arc::downgrade(active),
            sender: self.send.clone(),
            waker: Arc::clone(&self.waker),
        });
        match capturer.start_stream(request.clone(), sink.clone()) {
            Ok(handle) => Stream::Active(handle),
            Err(error) => {
                tracing::warn!(%id, %error, "Could not start live capture");
                let reason = error.to_string();
                let (status, stream) = match error {
                    CaptureError::DeviceRemoved => (
                        StreamStatus::Recovering { reason },
                        Stream::Pending {
                            waiting_for: WaitingFor::Device,
                            request,
                            paused: false,
                            refresh: false,
                        },
                    ),
                    _ => (StreamStatus::Fatal { reason }, Stream::Failed),
                };
                sink.send(AppEvent::Stream { id, status });
                stream
            }
        }
    }

    pub(super) fn update(&mut self, id: WidgetId, max_fps: Option<u8>, paused: Option<bool>) {
        match self.stream(id) {
            Some(Stream::Active(stream)) => {
                if paused == Some(true) {
                    stream.set_paused(true);
                }
                if let Some(fps) = max_fps {
                    stream.set_max_fps(fps);
                }
                if paused == Some(false) {
                    stream.set_paused(false);
                }
            }
            Some(Stream::Pending {
                request,
                paused: pending,
                ..
            }) => {
                if let Some(fps) = max_fps {
                    request.max_fps = fps;
                }
                if let Some(paused) = paused {
                    *pending = paused;
                }
            }
            _ => {}
        }
    }

    pub(super) fn refresh(&mut self, id: WidgetId) {
        match self.stream(id) {
            Some(Stream::Active(stream)) => stream.request_refresh(),
            Some(Stream::Pending { refresh, .. }) => *refresh = true,
            _ => {}
        }
    }

    pub(super) fn retry_after_rebuild(&mut self, capturer: &dyn ScreenCapturer) {
        self.retry_pending(WaitingFor::Device, capturer);
    }

    fn retry_pending(&mut self, reason: WaitingFor, capturer: &dyn ScreenCapturer) {
        let pending: Vec<_> = self
            .active
            .iter()
            .filter_map(|(&id, subscription)| match &subscription.stream {
                Stream::Pending {
                    waiting_for,
                    request,
                    paused,
                    refresh,
                } if *waiting_for == reason => Some((id, request.clone(), *paused, *refresh)),
                _ => None,
            })
            .collect();
        for (id, mut request, paused, refresh) in pending {
            let fps = request.max_fps;
            if paused {
                request.max_fps = 0;
            }
            self.start(id, request, capturer);
            self.update(id, Some(fps), Some(paused));
            if refresh {
                self.refresh(id);
            }
        }
    }

    pub(super) fn stop(&mut self, id: WidgetId) {
        if let Some(subscription) = self.active.remove(&id) {
            subscription.stop();
        }
    }

    pub(super) fn stop_all(&mut self) {
        for (_, subscription) in self.active.drain() {
            subscription.stop();
        }
    }

    pub(super) fn next_status(&self) -> Option<AppEvent> {
        self.receive
            .try_iter()
            .find_map(|(active, event)| (active.strong_count() != 0).then_some(event))
    }

    fn stream(&mut self, id: WidgetId) -> Option<&mut Stream> {
        Some(&mut self.active.get_mut(&id)?.stream)
    }
}

impl Drop for Streams {
    fn drop(&mut self) {
        self.stop_all();
    }
}

impl Subscription {
    fn stop(self) {
        drop(self.active);
        if let Stream::Active(stream) = self.stream {
            stream.stop();
        }
    }
}

struct StatusSink {
    active: Weak<()>,
    sender: mpsc::Sender<Status>,
    waker: Arc<dyn UiWaker>,
}

impl EventSink for StatusSink {
    fn send(&self, ev: AppEvent) {
        if self.active.strong_count() != 0 && self.sender.send((self.active.clone(), ev)).is_ok() {
            self.waker.wake();
        }
    }
}

#[cfg(test)]
mod tests;
