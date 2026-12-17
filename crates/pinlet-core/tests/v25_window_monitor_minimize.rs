//! Unit tests for `WindowMonitor` automatic minimize-to-cloak interception:
//! - `EVENT_SYSTEM_MINIMIZESTART` interception and debounce re-entrancy protection
//! - `IsIconic` monitor-timer fallback and manual-uncloak guard
//! - `EVENT_SYSTEM_FOREGROUND` taskbar activation auto-restore and transient bounce suppression
//! - Forced uncloak cleanup on single/multi-monitor widget close, source close, and app quit

use pinlet_core::{
    config::AppConfig,
    controller::{
        AppCommand, AppController, AppEvent, ForegroundTarget, PlatformCapabilities,
        SelectionOutcome, StreamStatus, WebCommand, WebEvent, WidgetAction, WidgetEvent,
        WindowMonitorTarget, MINIMIZE_INTERCEPT_DEBOUNCE_MS,
    },
    geometry::{MonitorId, MonitorInfo, ScreenRect, VirtualDesktop},
    hotkey::HotkeyAction,
    widget::{SourceHealth, WidgetId, WindowToken},
};

fn desktop() -> VirtualDesktop {
    let bounds = ScreenRect::new(0, 0, 1920, 1080);
    VirtualDesktop {
        monitors: vec![MonitorInfo {
            id: MonitorId(1),
            name: "Primary".into(),
            bounds,
            work_area: bounds,
            dpi: 96,
            scale: 1.0,
            is_primary: true,
            refresh_hz: 60.0,
        }],
    }
}

fn running_controller() -> AppController {
    let mut ctrl = AppController::new(AppConfig::default(), desktop());
    ctrl.set_capabilities(PlatformCapabilities {
        web_widgets: true,
        window_bound_capture: true,
        max_capture_fps: 60,
        ..Default::default()
    });
    ctrl.handle(AppEvent::Boot {
        autostart_launch: false,
    });
    ctrl
}

fn create_monitor(ctrl: &mut AppController, token: WindowToken) -> WidgetId {
    assert!(matches!(
        ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection))
            .as_slice(),
        [AppCommand::Web(WebCommand::ProbeActiveBrowser)]
    ));
    let target = WindowMonitorTarget {
        window: token,
        frame: ScreenRect::new(100, 100, 1000, 700),
        monitor: MonitorId(1),
        title: "TargetApp".into(),
    };
    ctrl.handle(AppEvent::Web(WebEvent::ForegroundProbed(
        ForegroundTarget::LocalWindow(target),
    )));
    let cmds = ctrl.handle(AppEvent::Selection(SelectionOutcome::RealtimeRegion {
        monitor: MonitorId(1),
        rect: ScreenRect::new(200, 200, 400, 300),
        window_hint: None,
    }));
    cmds.iter()
        .find_map(|cmd| match cmd {
            AppCommand::CreateWidget { state, .. } => Some(state.id),
            _ => None,
        })
        .expect("WindowMonitor must be created")
}

#[test]
fn minimize_start_intercepts_to_cloak_and_debounces_reentrant_events() {
    let mut ctrl = running_controller();
    let token = WindowToken(0xA001);
    let id = create_monitor(&mut ctrl, token);
    assert_eq!(ctrl.state().active_monitor_windows(), vec![token]);

    // 1. User clicks minimize at t = 1000 ms -> converts into DWMWA_CLOAK without stopping stream.
    ctrl.set_now_monotonic_ms(1_000);
    let intercepted = ctrl.handle(AppEvent::WindowMinimizeStarted(token));
    assert!(matches!(
        intercepted.as_slice(),
        [
            AppCommand::InterceptMinimizeToCloak { window },
            AppCommand::ApplyWidgetPatch { id: patched, patch }
        ] if *window == token && *patched == id && patch.source_cloaked == Some(true)
    ));
    let entry = &ctrl.state().monitors()[&id];
    assert!(entry.source_cloaked);
    assert!(entry.auto_cloaked_by_minimize);
    assert!(!entry.manually_uncloaked);
    assert_eq!(entry.last_minimize_intercept_ms, Some(1_000));
    assert!(ctrl.state().widgets().get(id).unwrap().is_live());

    // 2. Duplicate minimize event, timer poll, or transient foreground bounce within debounce
    //    window must all be ignored to prevent state re-entrancy loops.
    ctrl.set_now_monotonic_ms(1_000 + MINIMIZE_INTERCEPT_DEBOUNCE_MS - 1);
    assert!(ctrl
        .handle(AppEvent::WindowMinimizeStarted(token))
        .is_empty());
    assert!(ctrl
        .handle(AppEvent::WindowMinimizePolled(token))
        .is_empty());
    assert!(ctrl
        .handle(AppEvent::ForegroundWindowChanged(token))
        .is_empty());
    assert!(ctrl.state().monitors()[&id].auto_cloaked_by_minimize);
    assert!(ctrl.state().monitors()[&id].source_cloaked);

    // 3. After debounce elapses, taskbar activation (`EVENT_SYSTEM_FOREGROUND`) restores window.
    ctrl.set_now_monotonic_ms(1_000 + MINIMIZE_INTERCEPT_DEBOUNCE_MS);
    let restored = ctrl.handle(AppEvent::ForegroundWindowChanged(token));
    assert!(matches!(
        restored.as_slice(),
        [
            AppCommand::SetWindowCloak {
                window,
                cloaked: false
            },
            AppCommand::ApplyWidgetPatch { id: patched, patch }
        ] if *window == token && *patched == id && patch.source_cloaked == Some(false)
    ));
    let entry = &ctrl.state().monitors()[&id];
    assert!(!entry.source_cloaked);
    assert!(!entry.auto_cloaked_by_minimize);
    assert!(!entry.manually_uncloaked);

    // 4. Unrelated window minimize events are ignored.
    ctrl.set_now_monotonic_ms(5_000);
    assert!(ctrl
        .handle(AppEvent::WindowMinimizeStarted(WindowToken(0xDEAD)))
        .is_empty());
}

#[test]
fn timer_poll_fallback_respects_manual_uncloak_and_clears_minimized_health() {
    let mut ctrl = running_controller();
    let token = WindowToken(0xB002);
    let id = create_monitor(&mut ctrl, token);

    // Simulate WGC briefly marking the widget SourceMinimized before the fallback timer ticks.
    ctrl.handle(AppEvent::Stream {
        id,
        status: StreamStatus::SourceMinimized,
    });
    assert_eq!(
        ctrl.state().widgets().get(id).unwrap().health,
        SourceHealth::SourceMinimized
    );

    // 1. Monitor timer observes IsIconic(hwnd) == true -> auto-cloaks & clears minimized badge.
    ctrl.set_now_monotonic_ms(2_000);
    let polled = ctrl.handle(AppEvent::WindowMinimizePolled(token));
    assert!(matches!(
        polled.as_slice(),
        [
            AppCommand::InterceptMinimizeToCloak { window },
            AppCommand::ApplyWidgetPatch { id: patched, patch }
        ] if *window == token
            && *patched == id
            && patch.source_cloaked == Some(true)
            && patch.health == Some(SourceHealth::Ok)
    ));
    assert_eq!(
        ctrl.state().widgets().get(id).unwrap().health,
        SourceHealth::Ok
    );
    assert!(ctrl.state().monitors()[&id].auto_cloaked_by_minimize);

    // 2. Subsequent timer polls even past debounce do not loop while already auto-cloaked.
    ctrl.set_now_monotonic_ms(4_000);
    assert!(ctrl
        .handle(AppEvent::WindowMinimizePolled(token))
        .is_empty());

    // 3. User manually restores via right-click "Restore source window" -> sets manually_uncloaked.
    let manual_restore = ctrl.handle(AppEvent::Widget {
        id,
        event: WidgetEvent::ContextAction(WidgetAction::ToggleSourceCloak),
    });
    assert!(matches!(
        manual_restore.as_slice(),
        [
            AppCommand::SetWindowCloak {
                window,
                cloaked: false
            },
            AppCommand::ApplyWidgetPatch { id: patched, patch }
        ] if *window == token && *patched == id && patch.source_cloaked == Some(false)
    ));
    let entry = &ctrl.state().monitors()[&id];
    assert!(!entry.source_cloaked);
    assert!(!entry.auto_cloaked_by_minimize);
    assert!(entry.manually_uncloaked);

    // 4. Timer fallback MUST NOT auto-cloak again while manually_uncloaked is set.
    ctrl.set_now_monotonic_ms(6_000);
    assert!(ctrl
        .handle(AppEvent::WindowMinimizePolled(token))
        .is_empty());
    assert!(!ctrl.state().monitors()[&id].source_cloaked);

    // 5. Explicit new minimize action (`EVENT_SYSTEM_MINIMIZESTART`) re-arms and intercepts.
    ctrl.set_now_monotonic_ms(7_000);
    let re_intercepted = ctrl.handle(AppEvent::WindowMinimizeStarted(token));
    assert!(matches!(
        re_intercepted.as_slice(),
        [
            AppCommand::InterceptMinimizeToCloak { window },
            AppCommand::ApplyWidgetPatch { id: patched, patch }
        ] if *window == token && *patched == id && patch.source_cloaked == Some(true)
    ));
    assert!(ctrl.state().monitors()[&id].auto_cloaked_by_minimize);
    assert!(!ctrl.state().monitors()[&id].manually_uncloaked);
}

#[test]
fn closing_monitor_or_quitting_force_uncloaks_auto_cloaked_window() {
    let mut ctrl = running_controller();
    let token = WindowToken(0xC003);
    let first = create_monitor(&mut ctrl, token);
    let second = create_monitor(&mut ctrl, token);

    // Auto-cloak via minimize affects both monitors watching the same HWND.
    ctrl.set_now_monotonic_ms(1_000);
    let cmds = ctrl.handle(AppEvent::WindowMinimizeStarted(token));
    assert_eq!(
        cmds.iter()
            .filter(|cmd| matches!(cmd, AppCommand::InterceptMinimizeToCloak { window } if *window == token))
            .count(),
        1
    );
    assert!(ctrl.state().monitors()[&first].auto_cloaked_by_minimize);
    assert!(ctrl.state().monitors()[&second].auto_cloaked_by_minimize);

    // Closing the first monitor keeps the shared source window cloaked and hook active.
    let close_first = ctrl.handle(AppEvent::Widget {
        id: first,
        event: WidgetEvent::CloseRequested,
    });
    assert!(!close_first
        .iter()
        .any(|cmd| matches!(cmd, AppCommand::SetWindowCloak { cloaked: false, .. })));
    assert_eq!(ctrl.state().active_monitor_windows(), vec![token]);

    // Closing the last monitor forces DWMWA_CLOAK = 0 and clears active monitor set for UnhookWinEvent.
    let close_second = ctrl.handle(AppEvent::Widget {
        id: second,
        event: WidgetEvent::CloseRequested,
    });
    assert!(close_second.iter().any(|cmd| matches!(
        cmd,
        AppCommand::SetWindowCloak {
            window,
            cloaked: false
        } if *window == token
    )));
    assert!(ctrl.state().active_monitor_windows().is_empty());

    // Quitting Pinlet while an auto-cloaked monitor is alive also forces uncloak cleanup.
    let token2 = WindowToken(0xD004);
    let third = create_monitor(&mut ctrl, token2);
    ctrl.set_now_monotonic_ms(3_000);
    ctrl.handle(AppEvent::WindowMinimizeStarted(token2));
    assert!(ctrl.state().monitors()[&third].auto_cloaked_by_minimize);

    let quit_cmds = ctrl.handle(AppEvent::QuitRequested);
    assert!(quit_cmds.iter().any(|cmd| matches!(
        cmd,
        AppCommand::SetWindowCloak {
            window,
            cloaked: false
        } if *window == token2
    )));
    assert!(ctrl.state().active_monitor_windows().is_empty());
}

#[test]
fn frozen_monitor_on_source_close_drops_from_active_hook_and_ignores_minimize() {
    let mut ctrl = running_controller();
    let token = WindowToken(0xE005);
    let id = create_monitor(&mut ctrl, token);

    ctrl.set_now_monotonic_ms(1_000);
    ctrl.handle(AppEvent::WindowMinimizeStarted(token));
    assert!(ctrl.state().monitors()[&id].auto_cloaked_by_minimize);

    // Target exits -> monitor freezes, auto-cloak flags reset, and active monitor set becomes empty.
    ctrl.handle(AppEvent::Stream {
        id,
        status: StreamStatus::SourceClosed,
    });
    let entry = &ctrl.state().monitors()[&id];
    assert!(entry.frozen_on_close);
    assert!(!entry.source_cloaked);
    assert!(!entry.auto_cloaked_by_minimize);
    assert!(ctrl.state().active_monitor_windows().is_empty());

    // Subsequent minimize events for that stale token are ignored.
    ctrl.set_now_monotonic_ms(5_000);
    assert!(ctrl
        .handle(AppEvent::WindowMinimizeStarted(token))
        .is_empty());
}
