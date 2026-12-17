use crate::{
    config::SourceClosedPolicy,
    geometry::PhysSize,
    widget::{Interaction, Opacity, SourceHealth},
};

use super::*;

#[test]
fn t11_click_through_all_bases_the_toggle_on_any_normal_widget() {
    let mut locked = widget(2, false);
    locked.interaction = Interaction::Locked;
    let mut controller = with_widgets(AppConfig::default(), vec![widget(1, false), locked]);
    let event = AppEvent::Hotkey(HotkeyAction::ToggleClickThroughAll);
    for expected in [Interaction::ClickThrough, Interaction::Normal] {
        let commands = controller.handle(event.clone());
        assert_eq!(commands.len(), 3);
        for command in &commands[..2] {
            assert!(
                matches!(command, AppCommand::ApplyWidgetPatch { patch, .. } if patch.interaction == Some(expected))
            );
        }
        assert!(matches!(&commands[2], AppCommand::PersistWidgets(saved)
            if saved.iter().all(|widget| widget.interaction == expected)));
        assert!(controller
            .state()
            .widgets()
            .iter()
            .all(|widget| widget.interaction == expected));
        assert_eq!(controller.state().interactive(), Interactive::Idle);
    }
}

#[test]
fn t12_visibility_toggle_hides_a_mixed_set_and_then_shows_it() {
    let mut hidden = widget(2, false);
    hidden.visible = false;
    let mut controller = with_widgets(AppConfig::default(), vec![widget(1, false), hidden]);
    let event = AppEvent::Hotkey(HotkeyAction::ToggleVisibilityAll);
    for expected in [false, true] {
        let commands = controller.handle(event.clone());
        assert!(matches!(commands.as_slice(), [
            AppCommand::ApplyWidgetPatch { patch: first, .. },
            AppCommand::ApplyWidgetPatch { patch: second, .. },
            AppCommand::UpdateTray(tray),
            AppCommand::PersistWidgets(saved),
        ] if first.visible == Some(expected) && second.visible == Some(expected)
            && tray.all_visible == expected && tray.widgets.iter().all(|row| row.2 == expected)
            && saved.iter().all(|widget| widget.visible == expected)));
        assert!(controller
            .state()
            .widgets()
            .iter()
            .all(|widget| widget.visible == expected));
    }
}

#[test]
fn t13_opacity_wheel_updates_the_widget_and_persistence() {
    let mut initial = widget(1, false);
    initial.opacity = Opacity::new(0.50);
    let mut controller = with_widgets(AppConfig::default(), vec![initial]);
    assert!(
        matches!(controller.handle(widget_event(1, WidgetEvent::OpacityWheel { notches: 1 })).as_slice(), [
        AppCommand::ApplyWidgetPatch { patch, .. }, AppCommand::PersistWidgets(saved)
    ] if patch.opacity == Some(Opacity::new(0.55)) && saved[0].opacity.get() == 0.55)
    );
}

#[test]
fn t14_scale_wheel_keeps_the_center_and_ignores_locked_widgets() {
    let mut locked = widget(2, false);
    locked.interaction = Interaction::Locked;
    let mut controller = with_widgets(AppConfig::default(), vec![widget(1, false), locked]);
    assert!(
        matches!(controller.handle(widget_event(1, WidgetEvent::ScaleWheel { notches: 1 })).as_slice(), [
        AppCommand::ApplyWidgetPatch { patch, .. }, AppCommand::PersistWidgets(saved)
    ] if patch.frame == Some(ScreenRect::new(-2305, 96, 110, 88))
        && saved[0].frame == patch.frame.unwrap())
    );
    assert!(controller
        .handle(widget_event(2, WidgetEvent::ScaleWheel { notches: 1 }))
        .is_empty());
    assert_eq!(
        controller.state().widgets().get(WidgetId(2)).unwrap().frame,
        REGION
    );
}

#[test]
fn opacity_presets_are_absolute_at_any_wheel_step() {
    let mut config = AppConfig::default();
    config.widget.wheel_opacity_step = 0.17;
    let mut controller = with_widgets(config, vec![widget(1, false)]);
    for percent in [20, 40, 60, 80, 100, 0, 255] {
        let opacity = Opacity::new(f32::from(percent) / 100.0);
        assert!(matches!(
            controller.handle(context(1, WidgetAction::SetOpacityPercent(percent))).as_slice(),
            [AppCommand::ApplyWidgetPatch { patch, .. }, AppCommand::PersistWidgets(saved)]
                if patch.opacity == Some(opacity) && saved[0].opacity == opacity
        ));
    }
}

#[test]
fn global_widget_toggles_are_idle_only_and_persist_the_tray_result() {
    let mut locked = widget(1, false);
    locked.interaction = Interaction::Locked;
    let mut controller = with_widgets(AppConfig::default(), vec![locked]);
    controller.handle(begin());
    for action in [
        HotkeyAction::ToggleClickThroughAll,
        HotkeyAction::ToggleVisibilityAll,
    ] {
        assert!(controller.handle(AppEvent::Hotkey(action)).is_empty());
    }
    controller.handle(AppEvent::Selection(SelectionOutcome::Cancelled));
    assert!(
        matches!(controller.handle(AppEvent::Tray(TrayCommand::ToggleAllClickThrough)).as_slice(),
        [AppCommand::ApplyWidgetPatch { patch, .. }, AppCommand::PersistWidgets(saved)]
            if patch.interaction == Some(Interaction::Normal) && saved[0].interaction == Interaction::Normal)
    );
    assert!(
        matches!(controller.handle(AppEvent::Tray(TrayCommand::ToggleAllVisible)).as_slice(),
        [AppCommand::ApplyWidgetPatch { patch, .. }, AppCommand::UpdateTray(tray), AppCommand::PersistWidgets(saved)]
            if patch.visible == Some(false) && !tray.widgets[0].2 && !saved[0].visible)
    );
}

#[test]
fn t15_native_moves_and_resizes_update_registry_and_persist_without_patching() {
    let mut controller = with_widgets(AppConfig::default(), vec![widget(1, false)]);
    let moved = ScreenRect::new(-2000, 10, 100, 80);
    let resized = ScreenRect::new(-2000, 10, 200, 160);
    for (event, frame, scale) in [
        (WidgetEvent::Moved(moved), moved, 1.0),
        (WidgetEvent::Resized(resized), resized, 2.0),
    ] {
        assert!(
            matches!(controller.handle(widget_event(1, event)).as_slice(),
            [AppCommand::PersistWidgets(saved)] if saved[0].frame == frame && saved[0].scale == scale)
        );
        assert_eq!(
            controller.state().widgets().get(WidgetId(1)).unwrap().frame,
            frame
        );
    }
}

#[test]
fn t16_context_actions_pause_resume_refresh_and_switch_to_the_remembered_live_source() {
    let mut controller = with_widgets(AppConfig::default(), vec![widget(1, true)]);
    for (paused, expected_health) in [
        (true, SourceHealth::PausedByUser),
        (false, SourceHealth::Ok),
    ] {
        let commands = controller.handle(context(1, WidgetAction::TogglePause));
        assert!(matches!(commands.as_slice(), [
            AppCommand::UpdateStream { paused: Some(value), .. },
            AppCommand::ApplyWidgetPatch { patch, .. }
        ] if *value == paused && patch.health.as_ref() == Some(&expected_health)));
        assert_eq!(
            controller
                .state()
                .widgets()
                .get(WidgetId(1))
                .unwrap()
                .health,
            expected_health
        );
        assert!(matches!(
            controller
                .handle(context(1, WidgetAction::RefreshNow))
                .as_slice(),
            [AppCommand::RefreshWidgetNow(WidgetId(1))]
        ));
    }
    assert!(
        matches!(controller.handle(context(1, WidgetAction::ToggleMode)).as_slice(), [
        AppCommand::StopStream(WidgetId(1)), AppCommand::ApplyWidgetPatch { patch, .. }, AppCommand::PersistWidgets(_)
    ] if patch.mode_snapshot_freeze)
    );
    assert!(!controller
        .state()
        .widgets()
        .get(WidgetId(1))
        .unwrap()
        .is_live());
    assert!(controller
        .handle(stream(1, StreamStatus::SourceClosed))
        .is_empty());
    assert!(
        matches!(controller.handle(context(1, WidgetAction::ToggleMode)).as_slice(), [
        AppCommand::StartStream { request, .. }, AppCommand::PersistWidgets(_)
    ] if request.source == (CaptureSource::ScreenRegion { monitor: MonitorId(2), rect: REGION }))
    );
}

#[test]
fn t21_displays_changed_clamps_the_frame_and_restarts_the_remapped_region() {
    let mut controller = with_widgets(AppConfig::default(), vec![widget(1, true)]);
    let changed = VirtualDesktop {
        monitors: vec![monitor(1, PRIMARY)],
    };
    let expected = ScreenRect::new(0, REGION.y, REGION.w, REGION.h);
    let commands = controller.handle(AppEvent::DisplaysChanged(changed.clone()));
    assert!(matches!(commands.as_slice(), [
        AppCommand::ApplyWidgetPatch { patch, .. }, AppCommand::StopStream(WidgetId(1)),
        AppCommand::StartStream { request, .. }, AppCommand::PersistWidgets(saved)
    ] if patch.frame == Some(expected) && request.source == (CaptureSource::ScreenRegion { monitor: MonitorId(1), rect: expected })
        && saved[0].frame == expected));
    assert_eq!(controller.state().desktop(), &changed);
    let commands = controller.handle(AppEvent::DisplaysChanged(changed));
    assert!(matches!(
        &commands[1],
        AppCommand::UpdateStream {
            max_fps: Some(10),
            ..
        }
    ));
}

#[test]
fn unplug_and_replug_remap_the_source_independently_of_the_widget_frame() {
    let mut live = widget(7, true);
    let dragged_frame = ScreenRect::new(500, 30, 200, 160);
    live.frame = dragged_frame;
    let mut snapshot = widget(8, false);
    snapshot.visible = false;
    let mut controller = with_widgets(AppConfig::default(), vec![live, snapshot]);
    controller.handle(context(7, WidgetAction::TogglePause));
    let replacement_bounds = ScreenRect::new(-1800, -200, 1800, 1440);
    let clamped = REGION.clamp_inside(&replacement_bounds);
    for id in [3, 4] {
        let changed = VirtualDesktop {
            monitors: vec![monitor(1, PRIMARY), monitor(id, replacement_bounds)],
        };
        let commands = controller.handle(AppEvent::DisplaysChanged(changed));
        assert!(matches!(commands.as_slice(), [
            AppCommand::ApplyWidgetPatch { id: WidgetId(7), patch: live },
            AppCommand::StopStream(WidgetId(7)),
            AppCommand::StartStream { id: WidgetId(7), request },
            AppCommand::UpdateStream { id: WidgetId(7), paused: Some(true), .. },
            AppCommand::ApplyWidgetPatch { id: WidgetId(8), patch: snapshot },
            AppCommand::PersistWidgets(saved),
        ] if live.frame == Some(dragged_frame) && snapshot.frame == Some(clamped)
            && request.source == CaptureSource::ScreenRegion { monitor: MonitorId(id), rect: clamped }
            && request.max_fps == 0 && saved[0].frame == dragged_frame && !saved[1].visible));
    }
}

#[test]
fn t22_recovering_sets_capture_lost_and_patches_the_widget() {
    let mut controller = with_widgets(AppConfig::default(), vec![widget(1, true)]);
    let health = SourceHealth::CaptureLost {
        reason: "access lost".to_owned(),
    };
    assert!(
        matches!(controller.handle(stream(1, StreamStatus::Recovering { reason: "access lost".to_owned() })).as_slice(),
        [AppCommand::ApplyWidgetPatch { patch, .. }] if patch.health.as_ref() == Some(&health))
    );
    assert_eq!(
        controller
            .state()
            .widgets()
            .get(WidgetId(1))
            .unwrap()
            .health,
        health
    );
}

#[test]
fn t23_closed_capture_with_close_policy_removes_and_persists() {
    let mut config = AppConfig::default();
    config.widget.on_source_closed = SourceClosedPolicy::CloseWidget;
    let mut controller = with_widgets(config, vec![widget(1, true)]);
    assert!(
        matches!(controller.handle(stream(1, StreamStatus::SourceClosed)).as_slice(), [
        AppCommand::StopStream(WidgetId(1)), AppCommand::DestroyWidget(WidgetId(1)),
        AppCommand::PersistWidgets(saved), AppCommand::UpdateTray(tray)
    ] if saved.is_empty() && tray.widgets.is_empty())
    );
    assert!(controller.state().widgets().is_empty());
}

#[test]
fn recovery_minimize_restore_and_keep_closed_apply_the_expected_health() {
    let mut controller = with_widgets(AppConfig::default(), vec![widget(1, true)]);
    controller.handle(stream(
        1,
        StreamStatus::Recovering {
            reason: "retry".to_owned(),
        },
    ));
    for (status, health) in [
        (StreamStatus::Recovered, SourceHealth::Ok),
        (StreamStatus::SourceMinimized, SourceHealth::SourceMinimized),
        (StreamStatus::SourceRestored, SourceHealth::Ok),
        (StreamStatus::SourceClosed, SourceHealth::SourceClosed),
    ] {
        assert!(matches!(controller.handle(stream(1, status)).as_slice(),
            [AppCommand::ApplyWidgetPatch { patch, .. }] if patch.health.as_ref() == Some(&health)));
        assert_eq!(
            controller
                .state()
                .widgets()
                .get(WidgetId(1))
                .unwrap()
                .health,
            health
        );
    }
    assert!(controller
        .handle(stream(1, StreamStatus::Recovered))
        .is_empty());
}

#[test]
fn context_flags_reset_export_and_close_operate_on_one_widget() {
    let mut initial = widget(1, false);
    initial.frame = ScreenRect::new(-2400, 20, 200, 160);
    let mut controller = with_widgets(AppConfig::default(), vec![initial]);
    assert!(
        matches!(&controller.handle(context(1, WidgetAction::ToggleAlwaysOnTop))[0],
        AppCommand::ApplyWidgetPatch { patch, .. } if patch.always_on_top == Some(false))
    );
    assert!(
        matches!(&controller.handle(context(1, WidgetAction::SetInteraction(Interaction::Locked)))[0],
        AppCommand::ApplyWidgetPatch { patch, .. } if patch.interaction == Some(Interaction::Locked))
    );
    assert!(controller
        .handle(context(1, WidgetAction::ResetScale))
        .is_empty());
    controller.handle(context(
        1,
        WidgetAction::SetInteraction(Interaction::Normal),
    ));
    assert!(
        matches!(&controller.handle(context(1, WidgetAction::ResetScale))[0],
        AppCommand::ApplyWidgetPatch { patch, .. } if patch.frame == Some(ScreenRect::new(-2350, 60, 100, 80)))
    );
    assert_eq!(
        controller
            .state()
            .widgets()
            .get(WidgetId(1))
            .unwrap()
            .frame
            .size(),
        PhysSize::new(100, 80)
    );
    for (action, file) in [
        (WidgetAction::CopyToClipboard, false),
        (WidgetAction::SaveToFile, true),
    ] {
        assert!(matches!(controller.handle(context(1, action)).as_slice(), [
            AppCommand::Export(ExportRequest { source: ExportSource::Widget(WidgetId(1)), target, .. }),
        ] if matches!(target, ExportTarget::File { .. }) == file));
    }
    assert!(matches!(
        controller
            .handle(context(1, WidgetAction::Close))
            .as_slice(),
        [
            AppCommand::DestroyWidget(WidgetId(1)),
            AppCommand::PersistWidgets(_),
            AppCommand::UpdateTray(_)
        ]
    ));
}

#[test]
fn restart_preserves_pause_and_widget_creation_failure_rolls_back() {
    let mut controller = with_widgets(
        AppConfig::default(),
        vec![widget(1, true), widget(2, false)],
    );
    controller.handle(context(1, WidgetAction::TogglePause));
    assert!(controller
        .handle(stream(1, StreamStatus::SourceMinimized))
        .is_empty());
    assert!(matches!(
        controller.restart_live_streams().as_slice(),
        [
            AppCommand::StopStream(WidgetId(1)),
            AppCommand::StartStream {
                id: WidgetId(1),
                request: StreamRequest { max_fps: 0, .. },
            },
            AppCommand::UpdateStream {
                id: WidgetId(1),
                paused: Some(true),
                max_fps: Some(10),
            }
        ]
    ));
    assert!(
        matches!(controller.widget_creation_failed(WidgetId(1), "GPU unavailable").as_slice(), [
        AppCommand::StopStream(WidgetId(1)), AppCommand::Toast(ToastKind::Error, text),
        AppCommand::PersistWidgets(remaining), AppCommand::UpdateTray(_)
    ] if text == "Couldn't create widget: GPU unavailable" && remaining.len() == 1)
    );
    assert!(controller.state().widgets().get(WidgetId(1)).is_none());
    assert_eq!(controller.state().interactive(), Interactive::Idle);
}

#[test]
fn fatal_status_stops_the_stream_and_a_later_restart_can_clear_its_badge() {
    let mut controller = with_widgets(AppConfig::default(), vec![widget(1, true)]);
    let reason = "backend stopped".to_owned();
    assert!(matches!(
        controller.handle(stream(1, StreamStatus::Fatal { reason: reason.clone() })).as_slice(),
        [AppCommand::StopStream(WidgetId(1)), AppCommand::ApplyWidgetPatch { patch, .. }]
            if patch.health == Some(SourceHealth::Unsupported { reason })
    ));
    assert!(matches!(
        controller.restart_live_streams().as_slice(),
        [
            AppCommand::StopStream(WidgetId(1)),
            AppCommand::StartStream {
                id: WidgetId(1),
                ..
            }
        ]
    ));
    assert!(matches!(
        controller.handle(stream(1, StreamStatus::Started)).as_slice(),
        [AppCommand::ApplyWidgetPatch { patch, .. }] if patch.health == Some(SourceHealth::Ok)
    ));
}

#[test]
fn a_display_mode_notification_retries_a_region_that_failed_to_start() {
    let mut controller = with_widgets(AppConfig::default(), vec![widget(1, true)]);
    controller.handle(stream(
        1,
        StreamStatus::Fatal {
            reason: "Output changed during stream startup".into(),
        },
    ));
    let commands = controller.handle(AppEvent::DisplaysChanged(desktop()));
    assert!(matches!(commands.as_slice(), [
        AppCommand::ApplyWidgetPatch { .. },
        AppCommand::StopStream(WidgetId(1)),
        AppCommand::StartStream { id: WidgetId(1), request },
        AppCommand::PersistWidgets(_),
    ] if request.source == CaptureSource::ScreenRegion { monitor: MonitorId(2), rect: REGION }));
}

#[test]
fn losing_all_displays_stops_region_capture_and_returning_restarts_it() {
    let mut controller = with_widgets(AppConfig::default(), vec![widget(1, true)]);
    let commands = controller.handle(AppEvent::DisplaysChanged(VirtualDesktop::default()));
    assert!(matches!(commands.as_slice(), [
        AppCommand::ApplyWidgetPatch { patch, .. }, AppCommand::StopStream(WidgetId(1)), AppCommand::PersistWidgets(_)
    ] if matches!(&patch.health, Some(SourceHealth::CaptureLost { .. }))));
    let commands = controller.handle(AppEvent::DisplaysChanged(desktop()));
    assert!(matches!(
        commands.as_slice(),
        [
            AppCommand::ApplyWidgetPatch { .. },
            AppCommand::StopStream(WidgetId(1)),
            AppCommand::StartStream {
                id: WidgetId(1),
                ..
            },
            AppCommand::PersistWidgets(_)
        ]
    ));
    assert!(
        matches!(controller.handle(stream(1, StreamStatus::Started)).as_slice(),
        [AppCommand::ApplyWidgetPatch { patch, .. }] if patch.health == Some(SourceHealth::Ok))
    );
}
