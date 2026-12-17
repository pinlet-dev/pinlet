use std::sync::Mutex;

use pinlet_core::{
    geometry::ScreenRect,
    widget::{WidgetMode, WidgetState},
};

use super::*;
use crate::web_widget::{
    lease::released_count,
    teardown::{plan_teardown, CHECKPOINT_LIMIT, QUIT_LIMIT},
    tests::paths,
};

const GRACE: Duration = Duration::from_secs(3);

#[test]
fn e01_first_acquire_warms_the_engine() {
    let now = Instant::now();
    let mut engine = EnginePhaseMachine::Cold;
    assert!(matches!(engine.acquire(now, 0, 6), Ok(Acquire::Start)));
    assert_eq!(engine.view(), WebEngineState::Warming);
}

#[test]
fn e02_acquire_while_warming_waits_for_existing_environment() {
    let now = Instant::now();
    let mut engine = EnginePhaseMachine::Warming(now + GRACE);
    assert!(matches!(engine.acquire(now, 1, 6), Ok(Acquire::Wait)));
    assert_eq!(engine.deadline(), Some(now + GRACE));
}

#[derive(Default)]
struct RecordedEvents(Mutex<Vec<AppEvent>>);

impl EventSink for RecordedEvents {
    fn send(&self, event: AppEvent) {
        self.0.lock().unwrap().push(event);
    }
}

#[test]
fn e03_environment_failure_releases_and_reports_each_queued_widget() {
    let now = Instant::now();
    let recorded = Arc::new(RecordedEvents::default());
    let mut engine = EngineCore::new(paths("data/WebViewProfile"), recorded.clone());
    engine.phase = EnginePhaseMachine::Warming(now + GRACE);
    for id in [WidgetId(1), WidgetId(2)] {
        let state = WidgetState::from_selection(
            id,
            ScreenRect::new(0, 0, 100, 100),
            WidgetMode::Snapshot,
            &Default::default(),
            0,
        );
        engine.waiting.push_back((
            WebCreate {
                state,
                cookies: Vec::new(),
                handoff: None,
                wheel_opacity_step: 0.05,
                web: WebConfig::default(),
            },
            engine.leases.acquire(),
        ));
    }
    engine.fail_environment(WebError::Engine("fixture".into()), now);
    assert_eq!(engine.state(), WebEngineState::Failed);
    assert_eq!(engine.leases.count(), 0);
    assert!(engine.waiting.is_empty());
    let events = recorded.0.lock().unwrap();
    assert!(matches!(
        events.as_slice(),
        [
            AppEvent::Web(WebEvent::Engine(EngineView::Failed { .. })),
            AppEvent::Web(WebEvent::CreateFailed {
                id: WidgetId(1),
                ..
            }),
            AppEvent::Web(WebEvent::CreateFailed {
                id: WidgetId(2),
                ..
            }),
        ]
    ));
}

#[test]
fn e04_only_last_lease_starts_grace() {
    let now = Instant::now();
    let mut engine = EnginePhaseMachine::Warming(now);
    engine.environment_ready();
    engine.reconcile(now, 1, GRACE);
    assert_eq!(engine, EnginePhaseMachine::Warm);
    engine.reconcile(now, 0, GRACE);
    assert_eq!(engine, EnginePhaseMachine::Draining(now + GRACE));
}

#[test]
fn e05_reopen_during_grace_cancels_drain() {
    let now = Instant::now();
    let mut engine = EnginePhaseMachine::Draining(now + GRACE);
    assert!(matches!(engine.acquire(now, 0, 6), Ok(Acquire::Reuse)));
    assert_eq!(engine, EnginePhaseMachine::Warm);
    assert_eq!(engine.tick(now + GRACE), None);
}

#[test]
fn e06_grace_deadline_enters_closing() {
    let now = Instant::now();
    let mut engine = EnginePhaseMachine::Draining(now + GRACE);
    assert_eq!(engine.tick(now), None);
    assert_eq!(engine.tick(now + GRACE), Some(PhaseTimeout::Teardown));
    assert_eq!(engine, EnginePhaseMachine::Closing);
    assert!(matches!(
        engine.acquire(now + GRACE, 0, 6),
        Ok(Acquire::Wait)
    ));
}

#[test]
fn e07_failed_clears_at_timeout_and_can_be_retried_earlier() {
    let now = Instant::now();
    let mut engine = EnginePhaseMachine::Cold;
    engine.fail(now);
    assert_eq!(engine.tick(now + Duration::from_secs(9)), None);
    let mut manual = engine;
    assert!(matches!(manual.acquire(now, 0, 6), Ok(Acquire::Start)));
    assert_eq!(
        engine.tick(now + Duration::from_secs(10)),
        Some(PhaseTimeout::Retry)
    );
    assert_eq!(engine, EnginePhaseMachine::Cold);
}

#[test]
fn e08_limit_preserves_phase_and_deadline() {
    let now = Instant::now();
    let mut engine = EnginePhaseMachine::Warming(now + GRACE);
    assert!(matches!(
        engine.acquire(now, 6, 6),
        Err(WebError::LimitReached(6))
    ));
    assert_eq!(engine, EnginePhaseMachine::Warming(now + GRACE));
}

#[test]
fn e09_release_at_zero_saturates() {
    assert_eq!(released_count(0), 0);
    assert_eq!(released_count(1), 0);
}

#[test]
fn e10_zero_grace_expires_immediately() {
    let now = Instant::now();
    let mut engine = EnginePhaseMachine::Warm;
    engine.reconcile(now, 0, Duration::ZERO);
    assert_eq!(engine.tick(now), Some(PhaseTimeout::Teardown));
}

#[test]
fn e11_every_phase_can_shutdown() {
    let now = Instant::now();
    for mut engine in [
        EnginePhaseMachine::Cold,
        EnginePhaseMachine::Warming(now),
        EnginePhaseMachine::Warm,
        EnginePhaseMachine::Draining(now),
        EnginePhaseMachine::Closing,
        EnginePhaseMachine::Failed(now),
    ] {
        engine.shutdown();
        assert_eq!(engine, EnginePhaseMachine::Closing);
        assert_eq!(engine.deadline(), None);
    }
}

#[test]
fn e12_creation_and_grace_use_monotonic_deadlines() {
    let now = Instant::now();
    let mut engine = EnginePhaseMachine::Cold;
    engine.acquire(now, 0, 6).unwrap();
    assert_eq!(engine.deadline(), Some(now + CREATION_TIMEOUT));
    assert_eq!(
        engine.tick(now + CREATION_TIMEOUT),
        Some(PhaseTimeout::Environment)
    );
    engine.environment_ready();
    let release = now + Duration::from_millis(123);
    engine.reconcile(release, 0, GRACE);
    engine.reconcile(release + Duration::from_secs(1), 0, GRACE);
    assert_eq!(engine.deadline(), Some(release + GRACE));
}

#[test]
fn l01_drop_decrements_once() {
    let leases = Leases::default();
    let first = leases.acquire();
    let second = leases.acquire();
    drop(first);
    assert_eq!(leases.count(), 1);
    drop(second);
    assert_eq!(leases.count(), 0);
}

#[test]
fn l02_take_leaves_no_second_release_and_guard_can_outlive_owner() {
    let leases = Leases::default();
    let mut guard = Some(leases.acquire());
    drop(guard.take());
    drop(guard);
    assert_eq!(leases.count(), 0);
    let orphan = leases.acquire();
    drop(leases);
    drop(orphan);
}

#[test]
fn l03_error_path_releases_lease() {
    fn create(leases: &Leases) -> std::result::Result<Lease, ()> {
        let _lease = leases.acquire();
        Err(())
    }
    let leases = Leases::default();
    assert!(create(&leases).is_err());
    assert_eq!(leases.count(), 0);
}

#[test]
fn l04_warm_transition_keeps_pending_lease() {
    let now = Instant::now();
    let leases = Leases::default();
    let mut engine = EnginePhaseMachine::Cold;
    engine.acquire(now, leases.count(), 6).unwrap();
    let lease = leases.acquire();
    engine.environment_ready();
    engine.reconcile(now, leases.count(), GRACE);
    assert_eq!(engine, EnginePhaseMachine::Warm);
    drop(lease);
    engine.reconcile(now, leases.count(), GRACE);
    assert_eq!(engine.view(), WebEngineState::Draining);
}

#[test]
fn td01_checkpoints_before_closing_controllers() {
    let plan = plan_teardown(false, 14);
    assert_eq!(
        plan[..2],
        [
            TeardownStep::Checkpoint(CHECKPOINT_LIMIT),
            TeardownStep::DropHosts
        ]
    );
}

#[test]
fn td02_exit_retains_publisher_until_notification_or_five_seconds() {
    let plan = plan_teardown(false, 14);
    assert_eq!(
        plan[2..4],
        [
            TeardownStep::AwaitExit(Duration::from_secs(5)),
            TeardownStep::DropEnvironment
        ]
    );
}

#[test]
fn td03_releases_graphics_before_trim_and_cold_notification() {
    let plan = plan_teardown(false, 14);
    assert!(plan.ends_with(&[
        TeardownStep::DropGraphics,
        TeardownStep::Trim,
        TeardownStep::SetCold
    ]));
}

#[test]
fn td04_quit_uses_two_second_exit_limit() {
    assert_eq!(QUIT_LIMIT, Duration::from_secs(2));
    assert!(plan_teardown(true, 14).contains(&TeardownStep::AwaitExit(QUIT_LIMIT)));
}

#[test]
fn td05_disabled_promotion_starts_with_close() {
    assert_eq!(
        plan_teardown(false, 0).first(),
        Some(&TeardownStep::DropHosts)
    );
}
