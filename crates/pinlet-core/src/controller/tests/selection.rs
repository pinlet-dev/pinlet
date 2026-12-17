use crate::{
    config::{DefaultWidgetMode, ImageFormat},
    widget::WindowToken,
};

use super::*;

#[test]
fn t01_boot_enters_running_immediately_and_persists_repairs() {
    let mut config = AppConfig::default();
    config.export.jpeg_quality = 0;
    let mut controller = AppController::new(config, desktop());
    let commands = controller.handle(boot());
    assert!(matches!(commands.as_slice(), [
        AppCommand::RegisterHotkeys(_),
        AppCommand::UpdateTray(_),
        AppCommand::PersistConfig(config),
    ] if config.export.jpeg_quality == 50));
    assert_eq!(controller.state().lifecycle(), Lifecycle::Running);
}

#[test]
fn t02_autostart_restores_live_widgets_immediately() {
    let mut config = AppConfig::default();
    config.general.restore_widgets_on_start = true;
    let mut controller = AppController::new(config, desktop());
    controller.set_restored_widgets(vec![widget(12, true)]);
    let commands = controller.handle(AppEvent::Boot {
        autostart_launch: true,
    });
    assert!(matches!(commands.as_slice(), [
        AppCommand::RegisterHotkeys(_), AppCommand::UpdateTray(tray),
        AppCommand::CreateWidget { state, initial_frame_from_selection: false },
        AppCommand::StartStream { id: WidgetId(12), request },
    ] if state.id == WidgetId(12) && tray.widgets[0].0 == WidgetId(12) && request.id == StreamId(12)));
    assert_eq!(controller.state().lifecycle(), Lifecycle::Running);
    assert!(controller
        .state()
        .widgets()
        .get(WidgetId(12))
        .unwrap()
        .is_live());
    controller.handle(begin());
    let commands = controller.handle(selected(Modifiers::empty()));
    assert!(
        matches!(&commands[0], AppCommand::CreateWidget { state, .. } if state.id == WidgetId(13))
    );
}

#[test]
fn t03_boot_restores_enabled_widgets_once() {
    let mut config = AppConfig::default();
    config.general.restore_widgets_on_start = true;
    let mut controller = AppController::new(config, desktop());
    controller.set_restored_widgets(vec![widget(4, false)]);
    let commands = controller.handle(boot());
    assert!(matches!(
        commands.as_slice(),
        [
            AppCommand::RegisterHotkeys(_),
            AppCommand::UpdateTray(_),
            AppCommand::CreateWidget {
                initial_frame_from_selection: false,
                ..
            },
        ]
    ));
    assert_eq!(controller.state().lifecycle(), Lifecycle::Running);
    assert!(controller.handle(boot()).is_empty());
}

#[test]
fn restoration_uses_the_latest_display_layout_during_boot() {
    let mut config = AppConfig::default();
    config.general.restore_widgets_on_start = true;
    let mut controller = AppController::new(config, VirtualDesktop::default());
    let only_primary = VirtualDesktop {
        monitors: vec![monitor(1, PRIMARY)],
    };
    assert!(controller
        .handle(AppEvent::DisplaysChanged(only_primary.clone()))
        .is_empty());
    assert_eq!(controller.state().desktop(), &only_primary);
    controller.set_restored_widgets(vec![widget(20, false), widget(21, true)]);

    let replacement = monitor(3, ScreenRect::new(-1800, -100, 1800, 1200));
    let expected = REGION.clamp_inside(&replacement.bounds);
    let changed = VirtualDesktop {
        monitors: vec![replacement, monitor(1, PRIMARY)],
    };
    assert!(controller
        .handle(AppEvent::DisplaysChanged(changed))
        .is_empty());
    let commands = controller.handle(boot());
    assert!(matches!(commands.as_slice(), [
        AppCommand::RegisterHotkeys(_),
        AppCommand::UpdateTray(_),
        AppCommand::CreateWidget { state: saved, .. },
        AppCommand::CreateWidget { state: live, .. },
        AppCommand::StartStream { request, .. },
    ] if saved.frame == expected && live.frame == expected && request.source == CaptureSource::ScreenRegion {monitor: MonitorId(3), rect: expected}));
}

#[test]
fn pending_window_access_keeps_restored_bindings_and_new_pins_remain_screen_regions() {
    let mut config = AppConfig::default();
    config.general.restore_widgets_on_start = true;
    let mut controller = AppController::new(config, desktop());
    controller.set_window_capture_pending(true);
    let crop = ScreenRect::new(8, 12, REGION.w, REGION.h);
    let window = WindowToken(20);
    let mut saved = widget(7, true);
    saved.frame = ScreenRect::new(90, 70, REGION.w, REGION.h);
    saved.mode = WidgetMode::Live(LiveSource::Window {
        window,
        crop,
        title_hint: "Window".into(),
        fallback_region: REGION,
    });
    controller.set_restored_widgets(vec![saved]);
    assert!(controller.handle(boot()).iter().any(|cmd| {
        matches!(cmd, AppCommand::StartStream { id: WidgetId(7), request } if request.source == CaptureSource::Window { window, crop })
    }));
    controller.handle(begin());
    let commands = controller.handle(AppEvent::Selection(SelectionOutcome::Completed {
        monitor: MonitorId(2),
        rect: REGION,
        modifiers: Modifiers::empty(),
        window_hint: Some(WindowHint {
            window,
            frame: REGION,
            title: "Window".into(),
        }),
    }));
    assert!(
        matches!(&commands[1], AppCommand::StartStream { id: WidgetId(8), request } if request.source == CaptureSource::ScreenRegion { monitor: MonitorId(2), rect: REGION })
    );

    controller.set_window_capture_pending(false);
    let commands = controller.handle(stream(
        7,
        StreamStatus::Fatal {
            reason: "Access denied".into(),
        },
    ));
    assert!(matches!(commands.as_slice(), [
        AppCommand::StopStream(WidgetId(7)), AppCommand::StartStream { id: WidgetId(7), request }, AppCommand::PersistWidgets(_),
    ] if request.source == CaptureSource::ScreenRegion { monitor: MonitorId(2), rect: REGION }));
    assert_eq!(
        controller
            .state()
            .widgets()
            .get(WidgetId(7))
            .unwrap()
            .frame
            .origin(),
        ScreenRect::new(90, 70, 0, 0).origin()
    );
}

#[test]
fn t04_begin_selection_works_immediately_after_boot() {
    let mut controller = AppController::new(AppConfig::default(), desktop());
    controller.handle(boot());
    assert!(matches!(
        controller.handle(begin()).as_slice(),
        [AppCommand::BeginSelection(_)]
    ));
    assert_eq!(controller.state().lifecycle(), Lifecycle::Running);
    assert_eq!(controller.state().interactive(), Interactive::Selecting);
}

#[test]
fn t05_begins_selection_from_idle() {
    let mut controller = running(AppConfig::default());
    assert!(
        matches!(controller.handle(begin()).as_slice(), [AppCommand::BeginSelection(request)]
        if request.desktop == desktop() && request.accent == [0x4c, 0x8d, 0xff]
            && request.min_selection_px == 8 && request.frozen.is_empty() && request.windows.is_empty())
    );
    assert_eq!(controller.state().interactive(), Interactive::Selecting);
}

#[test]
fn t06_second_selection_hotkey_cancels_selection() {
    let mut controller = running(AppConfig::default());
    controller.handle(begin());
    assert!(matches!(
        controller.handle(begin()).as_slice(),
        [AppCommand::CancelSelection]
    ));
    assert_eq!(controller.state().interactive(), Interactive::Idle);
}

#[test]
fn t07_selection_cancelled_returns_to_idle_without_commands() {
    let mut controller = running(AppConfig::default());
    controller.handle(begin());
    assert!(controller
        .handle(AppEvent::Selection(SelectionOutcome::Cancelled))
        .is_empty());
    assert_eq!(controller.state().interactive(), Interactive::Idle);
    assert!(controller.handle(selected(Modifiers::empty())).is_empty());
}

#[test]
fn t08_selection_failure_toasts_and_returns_to_idle() {
    let mut controller = running(AppConfig::default());
    controller.handle(begin());
    let commands = controller.handle(AppEvent::Selection(SelectionOutcome::Failed(
        "capture unavailable".to_owned(),
    )));
    assert!(
        matches!(commands.as_slice(), [AppCommand::Toast(ToastKind::Error, text)] if text == "capture unavailable")
    );
    assert_eq!(controller.state().interactive(), Interactive::Idle);
}

#[test]
fn export_only_selection_toasts_without_creating_a_widget() {
    let mut controller = running(AppConfig::default());
    controller.set_pinning_enabled(false);
    controller.handle(begin());
    let commands = controller.handle(selected(Modifiers::empty()));
    assert!(
        matches!(commands.as_slice(), [AppCommand::Toast(ToastKind::Info, text)]
        if text == "贴图窗口将在 Milestone 4 接入")
    );
    assert_eq!(controller.state().interactive(), Interactive::Idle);
    assert!(controller.state().widgets().is_empty());
}

#[test]
fn t09_selection_pins_and_starts_the_preferred_window_capture() {
    let mut controller = running(AppConfig::default());
    controller.set_now_unix_ms(321);
    controller.set_capabilities(PlatformCapabilities {
        window_bound_capture: true,
        max_capture_fps: 5,
        ..Default::default()
    });
    controller.handle(AppEvent::Tray(TrayCommand::OpenSettings));
    controller.handle(begin());
    let commands = controller.handle(selected_inside_window());
    assert!(matches!(commands.as_slice(), [
        AppCommand::CreateWidget { state, initial_frame_from_selection: true },
        AppCommand::StartStream { id: WidgetId(1), request },
        AppCommand::PersistWidgets(persisted),
        AppCommand::UpdateTray(tray),
        AppCommand::UpdateSettingsWidgets(rows)
    ] if state.frame == REGION && state.created_at_unix_ms == 321
        && request.source == (CaptureSource::Window { window: WindowToken(42), crop: ScreenRect::new(20, 30, 100, 80) })
        && request.max_fps == 5 && persisted.len() == 1 && tray.widgets.len() == 1 && rows.len() == 1));
    assert_eq!(controller.state().interactive(), Interactive::Idle);
}

fn selected_inside_window() -> AppEvent {
    AppEvent::Selection(SelectionOutcome::Completed {
        monitor: MonitorId(2),
        rect: REGION,
        modifiers: Modifiers::empty(),
        window_hint: Some(WindowHint {
            window: WindowToken(42),
            frame: ScreenRect::new(-2320, 70, 200, 160),
            title: "Source".to_owned(),
        }),
    })
}

#[test]
fn unavailable_or_unpreferred_window_capture_uses_screen_region() {
    for (available, preferred) in [(false, true), (true, false)] {
        let mut config = AppConfig::default();
        config.capture.prefer_window_capture = preferred;
        let mut controller = running(config);
        controller.set_capabilities(PlatformCapabilities {
            window_bound_capture: available,
            ..Default::default()
        });
        controller.handle(begin());
        assert!(controller.handle(selected_inside_window()).iter().any(|command| matches!(
            command, AppCommand::StartStream { request, .. }
                if request.source == CaptureSource::ScreenRegion { monitor: MonitorId(2), rect: REGION }
        )));
    }
}

#[test]
fn failed_window_capture_keeps_the_widget_and_restarts_the_original_region() {
    let mut controller = running(AppConfig::default());
    controller.set_capabilities(PlatformCapabilities {
        window_bound_capture: true,
        ..Default::default()
    });
    controller.handle(begin());
    controller.handle(selected_inside_window());
    controller.handle(context(1, WidgetAction::TogglePause));
    let commands = controller.handle(stream(
        1,
        StreamStatus::Fatal {
            reason: "WGC failed".into(),
        },
    ));
    assert!(matches!(
        commands.as_slice(),
        [
            AppCommand::StopStream(WidgetId(1)),
            AppCommand::StartStream { id: WidgetId(1), request },
            AppCommand::UpdateStream { id: WidgetId(1), max_fps: Some(10), paused: Some(true) },
            AppCommand::PersistWidgets(widgets)
        ] if request.source == (CaptureSource::ScreenRegion { monitor: MonitorId(2), rect: REGION })
            && request.max_fps == 0
            && widgets[0].frame == REGION
            && widgets[0].health == crate::widget::SourceHealth::PausedByUser
    ));
}

#[test]
fn closed_window_under_keep_policy_releases_its_stream_and_marks_its_last_frame() {
    let mut controller = running(AppConfig::default());
    controller.set_capabilities(PlatformCapabilities {
        window_bound_capture: true,
        ..Default::default()
    });
    controller.handle(begin());
    controller.handle(selected_inside_window());
    let commands = controller.handle(stream(1, StreamStatus::SourceClosed));
    assert!(matches!(
        commands.as_slice(),
        [AppCommand::StopStream(WidgetId(1)), AppCommand::ApplyWidgetPatch { id: WidgetId(1), patch }]
            if patch.health == Some(crate::widget::SourceHealth::SourceClosed)
    ));
    assert_eq!(
        controller.state().widgets().get(WidgetId(1)).unwrap().frame,
        REGION
    );
}

#[test]
fn snapshot_default_pins_without_starting_a_stream_and_remembers_the_selection() {
    let mut config = AppConfig::default();
    config.widget.default_mode = DefaultWidgetMode::Snapshot;
    let mut controller = running(config);
    controller.seed_widget_ids_after(WidgetId(11));
    controller.handle(begin());
    let commands = controller.handle(selected(Modifiers::empty()));
    assert!(matches!(commands.as_slice(), [
        AppCommand::CreateWidget { state, initial_frame_from_selection: true },
        AppCommand::PersistWidgets(widgets), AppCommand::UpdateTray(tray)
    ] if state.id == WidgetId(12) && state.mode == WidgetMode::Snapshot
        && widgets[0].frame == REGION && tray.widgets[0].0 == WidgetId(12)));
    assert!(controller
        .handle(context(12, WidgetAction::RefreshNow))
        .is_empty());
    assert!(
        matches!(controller.handle(context(12, WidgetAction::ToggleMode)).as_slice(), [
        AppCommand::StartStream { id: WidgetId(12), request },
        AppCommand::PersistWidgets(_)
    ] if request.source == (CaptureSource::ScreenRegion { monitor: MonitorId(2), rect: REGION }))
    );
}

#[test]
fn live_manual_pins_a_screen_region_and_starts_at_zero_fps() {
    let mut config = AppConfig::default();
    config.widget.live_refresh = crate::widget::RefreshRate::Manual;
    let mut controller = running(config);
    controller.handle(begin());
    let commands = controller.handle(selected(Modifiers::empty()));
    assert!(matches!(commands.as_slice(), [
        AppCommand::CreateWidget { state, initial_frame_from_selection: true },
        AppCommand::StartStream { id: WidgetId(1), request }, ..
    ] if state.is_live() && request.max_fps == 0
        && request.source == (CaptureSource::ScreenRegion { monitor: MonitorId(2), rect: REGION })));
}

#[test]
fn t10_selection_modifiers_export_to_file_clipboard_or_both() {
    let mut controller = running(AppConfig::default());
    controller.handle(begin());
    let commands = controller.handle(selected(Modifiers::CTRL));
    assert!(matches!(
        commands.as_slice(),
        [AppCommand::Export(ExportRequest {
            request_id: 1,
            source: ExportSource::Selection(REGION, MonitorId(2)),
            target: ExportTarget::Clipboard
        })]
    ));
    controller.handle(begin());
    let commands = controller.handle(selected(Modifiers::SHIFT));
    assert!(matches!(
        commands.as_slice(),
        [AppCommand::Export(ExportRequest {
            request_id: 2,
            target: ExportTarget::File {
                dir: None,
                format: ImageFormat::Png,
                jpeg_quality: 90
            },
            ..
        })]
    ));
    controller.handle(begin());
    let commands = controller.handle(selected(Modifiers::CTRL | Modifiers::SHIFT));
    assert!(matches!(
        commands.as_slice(),
        [
            AppCommand::Export(ExportRequest {
                request_id: 3,
                target: ExportTarget::File { .. },
                ..
            }),
            AppCommand::Export(ExportRequest {
                request_id: 4,
                target: ExportTarget::Clipboard,
                ..
            }),
        ]
    ));
    assert!(controller.state().widgets().is_empty());
    assert_eq!(controller.state().interactive(), Interactive::Idle);
}

#[test]
fn snapshot_pin_and_export_copy_preference_have_separate_effects() {
    let mut config = AppConfig::default();
    config.widget.default_mode = DefaultWidgetMode::Snapshot;
    config.export.also_copy_when_saving = true;
    let mut controller = running(config);
    controller.handle(begin());
    assert!(matches!(
        controller.handle(selected(Modifiers::empty())).as_slice(),
        [AppCommand::CreateWidget { state, .. }, AppCommand::PersistWidgets(_), AppCommand::UpdateTray(_)]
        if state.mode == WidgetMode::Snapshot
    ));
    controller.handle(begin());
    assert!(matches!(
        controller.handle(selected(Modifiers::SHIFT)).as_slice(),
        [
            AppCommand::Export(ExportRequest {
                target: ExportTarget::File { .. },
                ..
            }),
            AppCommand::Export(ExportRequest {
                target: ExportTarget::Clipboard,
                ..
            }),
        ]
    ));
    let commands = controller.handle(context(1, WidgetAction::ToggleMode));
    assert!(
        matches!(commands.as_slice(), [AppCommand::StartStream { request, .. }, AppCommand::PersistWidgets(_)]
        if request.source == (CaptureSource::ScreenRegion { monitor: MonitorId(2), rect: REGION }))
    );
}
