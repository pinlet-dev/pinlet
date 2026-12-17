use std::{cell::RefCell, collections::VecDeque, rc::Rc, sync::Arc};

use pinlet_core::{
    controller::{AppEvent, PageEvent, ToastKind, WebEvent},
    i18n::NoticeText,
    widget::WidgetId,
};
use pinlet_platform::EventSink;

/// COM payloads stay on the STA. Only the wake signal crosses the event channel.
pub(super) struct Reply<T> {
    sink: Arc<dyn EventSink>,
    result: RefCell<Option<T>>,
}

impl<T> Reply<T> {
    pub fn new(sink: &Arc<dyn EventSink>) -> Rc<Self> {
        Rc::new(Self {
            sink: Arc::clone(sink),
            result: RefCell::new(None),
        })
    }

    pub fn complete(&self, result: T) {
        self.result.replace(Some(result));
        self.sink.send(AppEvent::Web(WebEvent::PlatformWork));
    }

    pub fn take(&self) -> Option<T> {
        self.result.take()
    }
}

pub(super) enum HostEvent {
    Page(WidgetId, PageEvent),
    Toast(ToastKind, NoticeText),
}

pub(super) struct CallbackQueue {
    events: RefCell<VecDeque<HostEvent>>,
    sink: Arc<dyn EventSink>,
}

impl CallbackQueue {
    pub fn new(sink: Arc<dyn EventSink>) -> Rc<Self> {
        Rc::new(Self {
            events: RefCell::default(),
            sink,
        })
    }

    pub fn push(&self, event: HostEvent) {
        self.events.borrow_mut().push_back(event);
        self.sink.send(AppEvent::Web(WebEvent::PlatformWork));
    }

    pub fn pop(&self) -> Option<HostEvent> {
        self.events.borrow_mut().pop_front()
    }
}
