//! UI-thread ingress contract for the optional browser companion.

use std::time::Instant;

use pinlet_core::web::{placement::ProbeResult, protocol::PageInfo};

pub use pinlet_core::{controller::IngressConnId, web::protocol::ClipReply};

/// Platform-defined wait handle, borrowed from the ingress service.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RawWaitHandle(pub usize);

pub trait ClipIngress {
    fn start(&mut self) -> Result<(), String>;
    fn stop(&mut self);
    fn reply(&mut self, conn: IngressConnId, reply: ClipReply);
    fn register_native_host(&mut self, extension_ids: &[String]) -> Result<(), String>;
    fn unregister_native_host(&mut self) -> Result<(), String>;
    fn wait_handle(&self) -> Option<RawWaitHandle>;
    fn on_signaled(&mut self);
    fn next_deadline(&self) -> Option<Instant> {
        None
    }
    fn on_timer(&mut self, _now: Instant) {}
    fn probe_viewport(&self, _page: &PageInfo) -> Option<ProbeResult> {
        None
    }
}

#[derive(Default)]
pub struct NullIngress;

impl ClipIngress for NullIngress {
    fn start(&mut self) -> Result<(), String> {
        Err("unsupported".into())
    }
    fn stop(&mut self) {}
    fn reply(&mut self, _: IngressConnId, _: ClipReply) {}
    fn register_native_host(&mut self, _: &[String]) -> Result<(), String> {
        Err("unsupported".into())
    }
    fn unregister_native_host(&mut self) -> Result<(), String> {
        Err("unsupported".into())
    }
    fn wait_handle(&self) -> Option<RawWaitHandle> {
        None
    }
    fn on_signaled(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_ingress_is_unsupported_and_exposes_no_handle() {
        let mut ingress: Box<dyn ClipIngress> = Box::new(NullIngress);
        assert_eq!(ingress.start(), Err("unsupported".into()));
        assert_eq!(ingress.register_native_host(&[]), Err("unsupported".into()));
        assert_eq!(ingress.unregister_native_host(), Err("unsupported".into()));
        ingress.reply(IngressConnId(1), ClipReply::Pong { v: 1 });
        ingress.on_signaled();
        ingress.stop();
        assert_eq!(ingress.wait_handle(), None);
    }
}
