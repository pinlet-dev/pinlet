use std::{cell::Cell, iter, rc::Rc};

use pinlet_core::geometry::{PhysPoint, ScreenRect};

use super::*;
use crate::capture::dxgi_dup::intersects_changes;

#[derive(Clone)]
struct ManualClock {
    start: Instant,
    elapsed: Rc<Cell<Duration>>,
}

impl ManualClock {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            elapsed: Rc::default(),
        }
    }

    fn at_ms(&self, ms: u64) {
        self.elapsed.set(Duration::from_millis(ms));
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Instant {
        self.start + self.elapsed.get()
    }
}

#[test]
fn repeated_frames_coalesce_until_the_consumer_clears_the_flag() {
    let notification = FrameNotification::default();
    assert!(!notification.take_pending());
    assert!(notification.mark_pending());
    assert!(!notification.mark_pending());
    assert!(notification.take_pending());
    assert!(notification.mark_pending());
}

#[test]
fn intersecting_updates_copy_inside_the_interval_and_notify_on_the_trailing_edge() {
    let clock = ManualClock::new();
    let mut schedule = FrameSchedule::new(clock.clone());
    let region = ScreenRect::new(20, 30, 40, 50);
    let first = schedule
        .dxgi_copy(true, || false)
        .expect("new texture needs a full copy");
    assert!(schedule.copied(first, true));
    assert_eq!(schedule.notice_in(10), Some(Duration::ZERO));
    schedule.notified(true);

    clock.at_ms(20);
    let touches_right = ScreenRect::new(60, 30, 10, 10);
    assert!(schedule
        .dxgi_copy(true, || {
            intersects_changes(region, iter::once(touches_right), iter::empty())
        })
        .is_none());
    assert_eq!(schedule.notice_in(10), None);

    let changed = ScreenRect::new(59, 30, 1, 1);
    for ms in [30, 45] {
        clock.at_ms(ms);
        let ticket = schedule
            .dxgi_copy(true, || {
                intersects_changes(region, iter::once(changed), iter::empty())
            })
            .expect("throttling should not skip the GPU copy");
        assert!(schedule.copied(ticket, true));
        assert_eq!(
            schedule.notice_in(10),
            Some(Duration::from_millis(100 - ms))
        );
    }

    clock.at_ms(99);
    assert_eq!(schedule.notice_in(10), Some(Duration::from_millis(1)));
    clock.at_ms(100);
    assert!(schedule.dxgi_copy(true, || false).is_none());
    assert_eq!(schedule.notice_in(10), Some(Duration::ZERO));
    schedule.notified(true);
    assert_eq!(schedule.notice_in(10), None);
}

#[test]
fn both_move_ends_are_tested_with_monitor_local_half_open_bounds() {
    let region = ScreenRect::new(20, 30, 40, 50);
    let remote = ScreenRect::new(75, 100, 4, 4);
    let near_origin = PhysPoint { x: 59, y: 79 };
    let remote_origin = remote.origin();
    let near_destination = ScreenRect::new(59, 79, 4, 4);
    let touching = PhysPoint { x: 60, y: 79 };
    assert!(intersects_changes(
        region,
        iter::empty(),
        iter::once((near_origin, remote))
    ));
    assert!(intersects_changes(
        region,
        iter::empty(),
        iter::once((remote_origin, near_destination))
    ));
    assert!(!intersects_changes(
        region,
        iter::empty(),
        iter::once((touching, remote))
    ));
    assert!(!intersects_changes(region, iter::empty(), iter::empty()));
}

#[test]
fn manual_capture_bypasses_notification_throttling_and_preserves_a_new_request() {
    let clock = ManualClock::new();
    let mut schedule = FrameSchedule::new(clock.clone());
    assert!(schedule.dxgi_copy(false, || true).is_none());
    schedule.request_refresh();
    let ticket = schedule.dxgi_copy(false, || false).unwrap();
    schedule.request_refresh();
    assert!(schedule.copied(ticket, false));
    assert_eq!(schedule.notice_in(0), Some(Duration::ZERO));
    schedule.notified(true);

    clock.at_ms(5);
    let newer = schedule.dxgi_copy(false, || false).unwrap();
    assert!(schedule.copied(newer, false));
    assert_eq!(schedule.notice_in(0), Some(Duration::ZERO));
    schedule.notified(true);
    assert!(schedule.dxgi_copy(false, || true).is_none());
    assert_eq!(schedule.notice_in(0), None);
}

#[test]
fn pausing_drops_the_automatic_tail_and_resuming_requests_a_full_copy() {
    let mut schedule = FrameSchedule::default();
    let first = schedule.dxgi_copy(true, || false).unwrap();
    schedule.copied(first, true);
    schedule.notified(true);
    let inflight = schedule.dxgi_copy(true, || true).unwrap();
    schedule.copied(inflight, true);
    assert!(schedule.notice_in(10).is_some());
    schedule.mode_changed(true, false);
    assert_eq!(schedule.notice_in(10), None);
    assert!(!schedule.copied(inflight, false));
    schedule.mode_changed(false, true);
    assert!(schedule.dxgi_copy(true, || false).is_some());
}

#[test]
fn gdi_polls_obey_the_five_fps_ceiling_even_after_manual_refresh() {
    let clock = ManualClock::new();
    let mut schedule = FrameSchedule::new(clock.clone());
    assert_eq!(schedule.poll_in(60, false), Some(Duration::ZERO));
    let ticket = schedule.begin_poll();
    schedule.copied(ticket, true);
    schedule.request_refresh();
    clock.at_ms(199);
    assert_eq!(schedule.poll_in(0, false), Some(Duration::from_millis(1)));
    clock.at_ms(200);
    assert_eq!(schedule.poll_in(0, false), Some(Duration::ZERO));
    let ticket = schedule.begin_poll();
    schedule.copied(ticket, false);
    assert_eq!(schedule.poll_in(0, false), None);
    assert_eq!(schedule.poll_in(1, false), Some(Duration::from_secs(1)));
}

#[test]
fn a_failed_post_keeps_the_final_notice_pending() {
    let clock = ManualClock::new();
    let mut schedule = FrameSchedule::new(clock.clone());
    let first = schedule.dxgi_copy(true, || false).unwrap();
    schedule.copied(first, true);
    schedule.notified(false);
    clock.at_ms(49);
    assert_eq!(schedule.notice_in(10), Some(Duration::from_millis(1)));
    clock.at_ms(50);
    assert_eq!(schedule.notice_in(10), Some(Duration::ZERO));
    schedule.notified(true);
    assert_eq!(schedule.notice_in(10), None);
}
