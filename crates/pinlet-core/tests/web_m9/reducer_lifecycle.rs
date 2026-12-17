use pinlet_core::{
    controller::{
        AppCommand, AppEvent, EngineView, ExportRequest, ExportSource, ExportTarget, PageEvent,
        ToastKind, TrayCommand, WebCommand, WebEvent, WidgetAction, WidgetEvent,
    },
    geometry::{PhysSize, ScreenRect},
    image::CpuImage,
    web::input_mode::{
        ModeRequest,
        WebInputMode::{Interactive, Pin},
    },
    widget::{
        persist::{PersistedState, PersistedWidget},
        SourceHealth, WidgetId,
    },
};

use super::{assert_mode, enter, from_widgets, web_event, widget, with_widgets};

#[test]
fn t69_web_process_crash_loses_health_and_interactive_mode() {
    let mut c = with_widgets(1);
    enter(&mut c, 1);
    let id = WidgetId(1);
    let commands = web_event(
        &mut c,
        WebEvent::Page {
            id,
            event: PageEvent::Crashed,
        },
    );
    assert_mode(&commands, 1, Pin);
    assert!(
        matches!(commands.last(), Some(AppCommand::ApplyWidgetPatch { patch, .. })
        if matches!(patch.health, Some(SourceHealth::CaptureLost { .. })))
    );
    assert!(matches!(
        c.state().widgets().get(id).unwrap().health,
        SourceHealth::CaptureLost { .. }
    ));
    web_event(
        &mut c,
        WebEvent::Page {
            id,
            event: PageEvent::NavDone,
        },
    );
    assert_eq!(
        c.state().widgets().get(id).unwrap().health,
        SourceHealth::Ok
    );
    web_event(
        &mut c,
        WebEvent::Page {
            id,
            event: PageEvent::ProcessFailed {
                kind: "Renderer".into(),
            },
        },
    );
    assert!(matches!(
        c.state().widgets().get(id).unwrap().health,
        SourceHealth::CaptureLost { .. }
    ));
}

#[test]
fn t70_page_title_updates_only_the_automatic_title() {
    let mut customized = widget(2);
    customized.title = "My clip".into();
    let mut c = from_widgets(vec![widget(1), customized], false);
    let result = web_event(
        &mut c,
        WebEvent::Page {
            id: WidgetId(1),
            event: PageEvent::Title("New page title".into()),
        },
    );
    assert!(
        matches!(result.as_slice(), [AppCommand::PersistWidgets(widgets), AppCommand::UpdateTray(_)]
        if widgets[0].title == "New page title")
    );
    let commands = web_event(
        &mut c,
        WebEvent::Page {
            id: WidgetId(2),
            event: PageEvent::Title("New page title".into()),
        },
    );
    assert!(commands.is_empty());
    assert_eq!(
        c.state().widgets().get(WidgetId(2)).unwrap().title,
        "My clip"
    );
}

#[test]
fn t71_engine_failure_mirrors_error_and_toasts_once_per_cause() {
    let mut c = with_widgets(1);
    enter(&mut c, 1);
    let failure = EngineView::Failed {
        reason: "Engine failure".into(),
    };
    let first = web_event(&mut c, WebEvent::Engine(failure.clone()));
    assert_mode(&first, 1, Pin);
    assert!(matches!(
        first.last(),
        Some(AppCommand::Toast(ToastKind::Error, _))
    ));
    assert!(web_event(&mut c, WebEvent::Engine(failure.clone())).is_empty());
    assert_eq!(c.state().web.engine, failure);
}

#[test]
fn t72_engine_phase_updates_open_settings() {
    let mut c = with_widgets(1);
    c.handle(AppEvent::Tray(TrayCommand::OpenSettings));
    for state in [
        EngineView::Warming,
        EngineView::Warm,
        EngineView::Draining,
        EngineView::Cold,
    ] {
        let cmds = web_event(&mut c, WebEvent::Engine(state.clone()));
        assert!(
            matches!(cmds.as_slice(), [AppCommand::UpdateSettingsWidgets(widgets)] if widgets.len() == 1)
        );
        assert_eq!(c.state().web.engine, state);
    }
}

#[test]
fn t73_closing_web_widgets_exits_interactive_then_destroys() {
    let id = WidgetId(1);
    for event in [
        AppEvent::Tray(TrayCommand::CloseWidget(id)),
        AppEvent::Widget {
            id,
            event: WidgetEvent::CloseRequested,
        },
        AppEvent::Widget {
            id,
            event: WidgetEvent::ContextAction(WidgetAction::Close),
        },
    ] {
        let mut c = with_widgets(1);
        enter(&mut c, 1);
        let cmds = c.handle(event);
        assert!(matches!(cmds.as_slice(), [
            AppCommand::Web(WebCommand::SetInputMode { mode: Pin, .. }),
            AppCommand::DestroyWidget(WidgetId(1)),
            AppCommand::PersistWidgets(widgets), AppCommand::UpdateTray(_)
        ] if widgets.is_empty()));
        assert!(c.state().web.modes.is_empty());
    }
}

#[test]
fn t74_preview_is_cropped_then_exported_via_v1_targets() {
    let mut c = with_widgets(1);
    let id = WidgetId(1);
    for (action, save) in [
        (WidgetAction::CopyToClipboard, false),
        (WidgetAction::SaveToFile, true),
    ] {
        let cmds = c.handle(AppEvent::Widget {
            id,
            event: WidgetEvent::ContextAction(action),
        });
        let [AppCommand::Web(WebCommand::CapturePreview {
            id: WidgetId(1),
            request_id,
        })] = cmds.as_slice()
        else {
            panic!("expected preview")
        };
        let mut image = CpuImage::new_zeroed(PhysSize::new(1920, 913));
        let offset = 120 * image.stride + 525 * 4;
        image.data[offset..offset + 4].copy_from_slice(&[71, 82, 93, 255]);
        let exports = web_event(
            &mut c,
            WebEvent::Preview {
                request_id: *request_id,
                result: Ok(Box::new(image)),
            },
        );
        let [AppCommand::Export(ExportRequest {
            source: ExportSource::Image(image),
            target,
            ..
        })] = exports.as_slice()
        else {
            panic!("expected cropped export")
        };
        assert_eq!(image.size, PhysSize::new(800, 450));
        assert_eq!(&image.data[..4], &[71, 82, 93, 255]);
        assert_eq!(matches!(target, ExportTarget::File { .. }), save);
    }
}

#[test]
fn t75_quit_stops_web_work_before_v1_quit_and_persists_companion_preference() {
    let mut c = from_widgets(vec![widget(1)], true);
    let commands = c.handle(AppEvent::QuitRequested);
    assert!(matches!(
        commands.first(),
        Some(AppCommand::Web(WebCommand::SetCompanion { enabled: false }))
    ));
    assert!(commands.iter().any(
        |cmd| matches!(cmd, AppCommand::PersistConfig(config) if config.web.companion.enabled)
    ));
    assert!(matches!(
        &commands[commands.len() - 2..],
        [AppCommand::Web(WebCommand::Shutdown), AppCommand::Quit]
    ));
    assert!(c.handle(AppEvent::QuitRequested).is_empty());

    let mut c = with_widgets(1);
    enter(&mut c, 1);
    let commands = c.handle(AppEvent::QuitRequested);
    assert!(matches!(
        commands.first(),
        Some(AppCommand::Web(WebCommand::SetInputMode { mode: Pin, .. }))
    ));
    assert!(!commands
        .iter()
        .any(|cmd| matches!(cmd, AppCommand::StopStream(WidgetId(1)))));
}

#[test]
fn t76_interactive_never_persisted() {
    let id = WidgetId(1);
    let mut c = with_widgets(1);
    enter(&mut c, 1);
    assert_eq!(c.state().web.modes[&id], Interactive);
    let cmds = c.handle(AppEvent::Widget {
        id,
        event: WidgetEvent::OpacityWheel { notches: -1 },
    });
    let widgets = cmds
        .iter()
        .find_map(|cmd| {
            if let AppCommand::PersistWidgets(widgets) = cmd {
                Some(widgets)
            } else {
                None
            }
        })
        .unwrap();
    let persisted = PersistedState {
        widgets: widgets.iter().map(PersistedWidget::from).collect(),
        ..Default::default()
    };
    let bytes = persisted.encode_json().unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(!text.contains("Interactive") && !text.contains("health"));
    let (loaded, _) = PersistedState::decode_json(&bytes).unwrap();
    let widget = loaded
        .widgets
        .into_iter()
        .next()
        .unwrap()
        .into_widget_state(None)
        .unwrap();
    assert_eq!(
        from_widgets(vec![widget], false).state().web.modes[&id],
        Pin
    );
}

#[test]
fn t77_one_interactive_at_a_time() {
    let mut c = with_widgets(3);
    for id in [1, 3, 2, 2, 1] {
        enter(&mut c, id);
        assert_eq!(c.state().web.interactive, Some(WidgetId(id)));
        assert_eq!(
            c.state()
                .web
                .modes
                .values()
                .filter(|mode| **mode == Interactive)
                .count(),
            1
        );
    }
    let stale = web_event(
        &mut c,
        WebEvent::Mode {
            id: WidgetId(2),
            req: ModeRequest::ForegroundDenied,
        },
    );
    assert!(stale.is_empty());
    assert_eq!(c.state().web.interactive, Some(WidgetId(1)));
}

#[test]
fn web_geometry_events_emit_final_application_without_a_capture_stream() {
    let mut c = with_widgets(1);
    let new_frame = ScreenRect::new(-100, 0, 960, 540);
    let commands = c.handle(AppEvent::Widget {
        id: WidgetId(1),
        event: WidgetEvent::Resized(new_frame),
    });
    assert!(matches!(commands.as_slice(), [
        AppCommand::PersistWidgets(_),
        AppCommand::Web(WebCommand::ApplyGeometry { id: WidgetId(1), k, frame, commit: pinlet_core::controller::GeometryCommit::Final })
    ] if *k == 1.5 && *frame == new_frame));
}
