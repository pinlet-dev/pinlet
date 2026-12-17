//! Frame notification coalescing and per-subscriber scheduling.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use pinlet_platform::StreamId;
use windows::Win32::{Foundation::WPARAM, UI::WindowsAndMessaging::WM_APP};

use crate::runtime::waker::WindowWaker;

pub(crate) const WM_APP_FRAME: u32 = WM_APP + 3;
pub(crate) const WM_APP_REBUILD_GFX: u32 = WM_APP + 5;
pub(super) const GDI_MAX_FPS: u8 = 5;

/// Tracks whether the UI thread already has a frame notification pending.
#[derive(Default)]
pub struct FrameNotification {
    pending: AtomicBool,
}

impl FrameNotification {
    /// Marks a frame ready and returns whether the producer should post a message.
    #[must_use]
    pub fn mark_pending(&self) -> bool {
        mark_pending(&self.pending)
    }

    /// Clears the pending flag when the UI thread takes the latest frame.
    pub fn take_pending(&self) -> bool {
        take_pending(&self.pending)
    }
}

pub(super) fn take_pending(flag: &AtomicBool) -> bool {
    flag.swap(false, Ordering::AcqRel)
}

fn mark_pending(flag: &AtomicBool) -> bool {
    !flag.swap(true, Ordering::AcqRel)
}

pub(super) fn post_frame(window: Option<&WindowWaker>, id: StreamId, flag: &AtomicBool) -> bool {
    if !mark_pending(flag) {
        return true;
    }
    if window.is_none_or(|window| window.post(WM_APP_FRAME, WPARAM(id.0 as usize))) {
        return true;
    }
    // Permit another post if the native queue was full.
    flag.store(false, Ordering::Release);
    false
}

pub(super) trait Clock {
    fn now(&self) -> Instant;
}

#[derive(Default)]
pub(super) struct MonotonicClock;

impl Clock for MonotonicClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// Identifies the capture requested when a worker took its snapshot of the subscriber.
#[derive(Clone, Copy)]
pub(super) struct CaptureTicket {
    generation: u64,
    refresh: Option<u64>,
}

impl CaptureTicket {
    pub(super) fn is_refresh(self) -> bool {
        self.refresh.is_some()
    }
}

pub(super) struct FrameSchedule<C = MonotonicClock> {
    clock: C,
    last_notice: Option<Instant>,
    last_poll: Option<Instant>,
    retry_notice_at: Option<Instant>,
    pending_notice: bool,
    immediate_notice: bool,
    full_copy: bool,
    generation: u64,
    refresh: Option<u64>,
    next_refresh: u64,
}

impl Default for FrameSchedule {
    fn default() -> Self {
        Self::new(MonotonicClock)
    }
}

impl<C: Clock> FrameSchedule<C> {
    pub(super) fn new(clock: C) -> Self {
        Self {
            clock,
            last_notice: None,
            last_poll: None,
            retry_notice_at: None,
            pending_notice: false,
            immediate_notice: false,
            full_copy: true,
            generation: 0,
            refresh: None,
            next_refresh: 0,
        }
    }

    pub(super) fn reset_texture(&mut self) {
        self.full_copy = true;
        self.generation = self.generation.wrapping_add(1);
        self.pending_notice = false;
        self.immediate_notice = false;
        self.retry_notice_at = None;
    }

    pub(super) fn mode_changed(&mut self, was_automatic: bool, automatic: bool) {
        if automatic && !was_automatic {
            self.full_copy = true;
        }
        if !automatic && !self.immediate_notice {
            self.pending_notice = false;
        }
    }

    pub(super) fn request_refresh(&mut self) {
        self.next_refresh = self.next_refresh.wrapping_add(1);
        self.refresh = Some(self.next_refresh);
    }

    pub(super) fn wants_capture(&self, automatic: bool) -> bool {
        automatic || self.refresh.is_some()
    }

    pub(super) fn wants_full_copy(&self, automatic: bool) -> bool {
        self.refresh.is_some() || (automatic && self.full_copy)
    }

    pub(super) fn dxgi_copy(
        &self,
        automatic: bool,
        intersects_changes: impl FnOnce() -> bool,
    ) -> Option<CaptureTicket> {
        (self.wants_full_copy(automatic) || (automatic && intersects_changes()))
            .then(|| self.ticket())
    }

    pub(super) fn poll_in(&self, automatic_fps: u8, force_only: bool) -> Option<Duration> {
        let fps = if self.refresh.is_some() {
            GDI_MAX_FPS
        } else if force_only && !self.full_copy {
            return None;
        } else {
            automatic_fps.min(GDI_MAX_FPS)
        };
        (fps != 0).then(|| self.delay(self.last_poll, fps))
    }

    pub(super) fn begin_poll(&mut self) -> CaptureTicket {
        self.last_poll = Some(self.clock.now());
        self.ticket()
    }

    fn ticket(&self) -> CaptureTicket {
        CaptureTicket {
            generation: self.generation,
            refresh: self.refresh,
        }
    }

    pub(super) fn copied(&mut self, ticket: CaptureTicket, automatic: bool) -> bool {
        if ticket.generation != self.generation {
            return false;
        }
        let forced = ticket.refresh.is_some();
        if forced && ticket.refresh == self.refresh {
            self.refresh = None;
        }
        // A pause or manual-mode switch can race an automatic copy. Require a new
        // full copy on resume and suppress the stopped automatic notification.
        if automatic || forced {
            self.full_copy = false;
            self.pending_notice = true;
            self.immediate_notice |= forced;
            return true;
        }
        false
    }

    pub(super) fn notice_in(&self, fps: u8) -> Option<Duration> {
        self.pending_notice.then(|| {
            let now = self.clock.now();
            let retry = self
                .retry_notice_at
                .map_or(Duration::ZERO, |at| at.saturating_duration_since(now));
            let interval = if self.immediate_notice {
                Duration::ZERO
            } else {
                self.delay(self.last_notice, fps.max(1))
            };
            interval.max(retry)
        })
    }

    pub(super) fn notified(&mut self, posted: bool) {
        let now = self.clock.now();
        if posted {
            self.last_notice = Some(now);
            self.pending_notice = false;
            self.immediate_notice = false;
            self.retry_notice_at = None;
        } else {
            self.retry_notice_at = Some(now + Duration::from_millis(50));
        }
    }

    fn delay(&self, previous: Option<Instant>, fps: u8) -> Duration {
        let interval = Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(fps)));
        previous.map_or(Duration::ZERO, |last| {
            (last + interval).saturating_duration_since(self.clock.now())
        })
    }
}

#[cfg(test)]
mod tests;
