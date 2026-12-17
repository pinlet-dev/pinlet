pub use pinlet_core::controller::AppEvent;

pub trait EventSink: Send + Sync + 'static {
    /// Queues an event from any thread for the UI thread to handle.
    /// Once the receiver has shut down, the implementation may discard the event.
    fn send(&self, ev: AppEvent);
}

pub trait UiWaker: Send + Sync + 'static {
    /// Requests a UI-loop wake from any thread. Implementations may coalesce requests.
    /// A closed destination is handled internally, since there is no error return.
    fn wake(&self);
}
