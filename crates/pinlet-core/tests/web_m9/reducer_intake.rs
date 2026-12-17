use pinlet_core::{
    controller::{
        AppCommand, AppEvent, CompanionState, IngressConnId, Interactive, ToastKind, TrayCommand,
        WebCommand, WebErrorInfo, WebEvent,
    },
    geometry::ScreenRect,
    hotkey::{HotkeyAction, Modifiers},
    web::protocol::{ClipCreateRequest, ClipReply, ErrCode, RefreshCookiesRequest},
    widget::WidgetId,
};
use serde_json::json;

use super::{created_id, from_widgets, running, web_event, widget};
use crate::{clip_request, desktop, spec};

const CONN: IngressConnId = IngressConnId(5);

fn request() -> ClipCreateRequest {
    serde_json::from_value(clip_request()).unwrap()
}

fn clip(request: ClipCreateRequest) -> AppEvent {
    AppEvent::Web(WebEvent::ClipRequested {
        conn: CONN,
        req: Box::new(request),
    })
}

fn assert_reply(commands: &[AppCommand], expected: ErrCode) {
    assert!(
        matches!(commands.first(), Some(AppCommand::Web(WebCommand::ReplyIngress {
        conn: CONN, reply: ClipReply::Error { code, .. }
    })) if *code == expected),
        "{commands:?}"
    );
}

#[test]
fn t50_idle_realtime_capture_probes_active_browser_on_tray_or_hotkey() {
    for action in [
        AppEvent::Tray(TrayCommand::PinWebRegion),
        AppEvent::Hotkey(HotkeyAction::BeginWebSelection),
    ] {
        let mut c = running(true, false);
        assert!(matches!(
            c.handle(action.clone()).as_slice(),
            [AppCommand::Web(WebCommand::ProbeActiveBrowser)]
        ));
        assert!(c.handle(action).is_empty());
    }
}

#[test]
fn t51_probed_browser_opens_inplace_realtime_web_selection_and_pins_web_widget() {
    use pinlet_core::{
        controller::{ActiveBrowserTarget, SelectionOutcome, SelectionPurpose},
        geometry::MonitorId,
        web::WebUrl,
    };
    let mut c = running(true, false);
    c.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    let target = ActiveBrowserTarget {
        url: WebUrl::parse("https://example.test/app").unwrap(),
        viewport: ScreenRect::new(0, 80, 1280, 800),
        monitor: MonitorId(1),
        dpr: 1.0,
        title: "Example App".into(),
    };
    let cmds = web_event(&mut c, WebEvent::BrowserProbed(Some(target)));
    assert!(matches!(
        cmds.as_slice(),
        [AppCommand::BeginSelection(req)]
            if matches!(req.purpose, SelectionPurpose::RealtimeWeb(_))
    ));
    assert_eq!(c.state().interactive(), Interactive::Selecting);

    let selected = ScreenRect::new(100, 160, 400, 300);
    let pinned = c.handle(AppEvent::Selection(SelectionOutcome::RealtimeRegion {
        monitor: MonitorId(1),
        rect: selected,
        window_hint: None,
    }));
    assert!(matches!(
        pinned.as_slice(),
        [
            AppCommand::Web(WebCommand::Create(create)),
            AppCommand::PersistWidgets(_),
            AppCommand::UpdateTray(_)
        ] if create.state.frame == selected
    ));
    assert_eq!(c.state().interactive(), Interactive::Idle);
}

#[test]
fn t52_non_browser_or_internal_page_uses_clipboard_or_url_prompt_never_wgc() {
    use pinlet_core::web::WebUrl;

    let mut c = running(true, false);
    c.handle(AppEvent::Tray(TrayCommand::PinWebRegion));
    let cmds = web_event(&mut c, WebEvent::BrowserProbed(None));
    assert!(matches!(
        cmds.as_slice(),
        [AppCommand::Web(WebCommand::ReadClipboardForPicker)]
    ));

    let url = WebUrl::parse("https://example.test/live").unwrap();
    let pick = web_event(&mut c, WebEvent::ClipboardText(Some(url.as_str().into())));
    assert!(matches!(
        pick.as_slice(),
        [AppCommand::Web(WebCommand::BeginPicker { url: chosen })] if *chosen == url
    ));
}

#[test]
fn t53_unavailable_or_disabled_runtime_notifies_and_never_falls_back_to_wgc() {
    for (runtime, enabled) in [(false, true), (true, false)] {
        let mut c = running(runtime, false);
        let mut config = c.state().config().clone();
        config.web.enabled = enabled;
        c.handle(AppEvent::SettingsChanged(Box::new(config)));
        let cmds = c.handle(AppEvent::Tray(TrayCommand::PinWebRegion));
        assert!(matches!(
            cmds.as_slice(),
            [AppCommand::Toast(ToastKind::Warn, _)]
        ));
    }
}

#[test]
fn t54_regular_screenshot_copies_and_saves_without_creating_floating_widget() {
    use pinlet_core::{
        controller::{ExportOutcome, ExportTarget, NotificationCard, SelectionOutcome},
        geometry::MonitorId,
    };
    use std::path::PathBuf;

    let mut c = running(true, false);
    c.handle(AppEvent::Hotkey(HotkeyAction::BeginSelection));
    let frame = ScreenRect::new(40, 40, 300, 200);
    let cmds = c.handle(AppEvent::Selection(SelectionOutcome::StaticPin {
        monitor: MonitorId(1),
        rect: frame,
        modifiers: Modifiers::empty(),
    }));
    assert!(matches!(
        cmds.as_slice(),
        [
            AppCommand::Export(copy_req),
            AppCommand::Export(file_req),
        ] if copy_req.target == ExportTarget::Clipboard
            && matches!(file_req.target, ExportTarget::File { .. })
    ));
    assert!(c.state().widgets().is_empty());
    let file_id = match &cmds[1] {
        AppCommand::Export(req) => req.request_id,
        _ => unreachable!(),
    };
    let done = c.handle(AppEvent::ExportFinished {
        request_id: file_id,
        result: Ok(ExportOutcome::File(PathBuf::from("shot.png"))),
    });
    assert!(matches!(
        done.as_slice(),
        [AppCommand::ShowNotificationCard(
            NotificationCard::ScreenshotSaved { path }
        )] if path == &PathBuf::from("shot.png")
    ));
}

#[test]
fn t55_cancelled_realtime_web_selection_returns_to_idle() {
    use pinlet_core::{
        controller::{ActiveBrowserTarget, SelectionOutcome},
        geometry::MonitorId,
        web::WebUrl,
    };
    let mut c = running(true, false);
    c.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    web_event(
        &mut c,
        WebEvent::BrowserProbed(Some(ActiveBrowserTarget {
            url: WebUrl::parse("https://example.test").unwrap(),
            viewport: ScreenRect::new(0, 80, 1280, 800),
            monitor: MonitorId(1),
            dpr: 1.0,
            title: "Example".into(),
        })),
    );
    assert_eq!(c.state().interactive(), Interactive::Selecting);
    assert!(c
        .handle(AppEvent::Selection(SelectionOutcome::Cancelled))
        .is_empty());
    assert_eq!(c.state().interactive(), Interactive::Idle);
}

#[test]
fn t56_region_and_fullscreen_recording_lifecycle_shows_card_and_localized_cancel() {
    use pinlet_core::{
        controller::{NotificationCard, RecordingTarget, SelectionOutcome},
        geometry::MonitorId,
        recording::RecordingControlAction,
    };
    use std::path::PathBuf;

    let mut c = running(true, false);
    c.handle(AppEvent::Tray(TrayCommand::RecordRegion));
    let start = c.handle(AppEvent::Selection(SelectionOutcome::RecordRegion {
        monitor: MonitorId(1),
        rect: ScreenRect::new(10, 10, 640, 480),
    }));
    assert!(matches!(
        start.as_slice(),
        [AppCommand::StartRecording {
            target: RecordingTarget::Region { .. },
            ..
        }]
    ));
    let pause = c.handle(AppEvent::RecordingControl(
        RecordingControlAction::TogglePause,
    ));
    assert!(matches!(
        pause.as_slice(),
        [AppCommand::ControlRecording(
            RecordingControlAction::TogglePause
        )]
    ));
    let saved = c.handle(AppEvent::RecordingFinished(Ok(PathBuf::from("clip.mp4"))));
    assert!(matches!(
        saved.as_slice(),
        [AppCommand::ShowNotificationCard(
            NotificationCard::RecordingSaved { path }
        )] if path == &PathBuf::from("clip.mp4")
    ));

    let full = c.handle(AppEvent::Tray(TrayCommand::RecordFullScreen));
    assert!(matches!(
        full.as_slice(),
        [AppCommand::StartRecording {
            target: RecordingTarget::FullScreenAtCursor,
            ..
        }]
    ));
    let cancelled = c.handle(AppEvent::RecordingCancelled);
    assert!(matches!(
        cancelled.as_slice(),
        [AppCommand::Toast(ToastKind::Info, _)]
    ));
}

#[test]
fn t57_screen_hotkey_cancels_active_realtime_web_selection() {
    use pinlet_core::{controller::ActiveBrowserTarget, geometry::MonitorId, web::WebUrl};
    let mut c = running(true, false);
    c.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    web_event(
        &mut c,
        WebEvent::BrowserProbed(Some(ActiveBrowserTarget {
            url: WebUrl::parse("https://example.test").unwrap(),
            viewport: ScreenRect::new(0, 80, 1280, 800),
            monitor: MonitorId(1),
            dpr: 1.0,
            title: "Example".into(),
        })),
    );
    assert_eq!(c.state().interactive(), Interactive::Selecting);
    assert!(matches!(
        c.handle(AppEvent::Hotkey(HotkeyAction::BeginSelection))
            .as_slice(),
        [AppCommand::CancelSelection]
    ));
    assert_eq!(c.state().interactive(), Interactive::Idle);
}

#[test]
fn t58_display_changes_cancel_active_selection_before_display_patches() {
    use pinlet_core::{controller::ActiveBrowserTarget, geometry::MonitorId, web::WebUrl};
    let mut c = running(true, false);
    c.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    web_event(
        &mut c,
        WebEvent::BrowserProbed(Some(ActiveBrowserTarget {
            url: WebUrl::parse("https://example.test").unwrap(),
            viewport: ScreenRect::new(0, 80, 1280, 800),
            monitor: MonitorId(1),
            dpr: 1.0,
            title: "Example".into(),
        })),
    );
    assert!(matches!(
        c.handle(AppEvent::DisplaysChanged(desktop())).first(),
        Some(AppCommand::CancelSelection)
    ));
    assert_eq!(c.state().interactive(), Interactive::Idle);
}

#[test]
fn t59_companion_create_reserves_id_and_waits_for_engine() {
    let mut c = running(true, true);
    let mut req = request();
    req.cookie_policy = pinlet_core::web::CookiePolicy::All;
    req.cookies = vec![serde_json::from_value(json!({
        "name":"session-fixture", "value":"sample", "domain":"example.test", "path":"/",
        "secure":true, "http_only":true
    }))
    .unwrap()];
    let commands = c.handle(clip(req));
    assert!(
        matches!(commands.as_slice(), [AppCommand::Web(WebCommand::Create(create))]
        if create.state.frame == ScreenRect::new(685, 310, 800, 450) && create.cookies.is_empty())
    );
    let id = created_id(&commands);
    assert_eq!(c.state().web.pending_clips[&CONN].id, id);
    assert!(c.handle(AppEvent::DisplaysChanged(desktop())).iter().any(
        |command| matches!(command, AppCommand::PersistWidgets(widgets) if widgets.is_empty())
    ));
}

#[test]
fn t60_bad_requests_return_protocol_codes_without_creating_widgets() {
    let mut c = running(true, true);
    let mut bad = request();
    bad.page.url = "file:///example".into();
    assert_reply(&c.handle(clip(bad)), ErrCode::Invalid);
    let mut bad = request();
    bad.v = 2;
    assert_reply(&c.handle(clip(bad)), ErrCode::VersionMismatch);
    assert!(c.state().widgets().is_empty());
}

#[test]
fn t61_runtime_missing_replies_and_toasts_once() {
    let mut c = running(false, true);
    let first = c.handle(clip(request()));
    let second = c.handle(clip(request()));
    assert_reply(&first, ErrCode::RuntimeMissing);
    assert_reply(&second, ErrCode::RuntimeMissing);
    assert_eq!(first.len(), 2);
    assert_eq!(second.len(), 1);
}

#[test]
fn t62_full_engine_returns_busy() {
    let mut c = from_widgets(vec![widget(1)], true);
    let mut config = c.state().config().clone();
    config.web.max_widgets = 1;
    c.handle(AppEvent::SettingsChanged(Box::new(config)));
    assert_reply(&c.handle(clip(request())), ErrCode::Busy);
}

#[test]
fn t63_opt_in_rate_limit_and_pending_request_guard() {
    assert_reply(
        &running(true, false).handle(clip(request())),
        ErrCode::Declined,
    );
    let mut c = running(true, true);
    let id = created_id(&c.handle(clip(request())));
    c.set_now_unix_ms(1000);
    assert_reply(&c.handle(clip(request())), ErrCode::Declined);
    web_event(&mut c, WebEvent::Created { id });
    let id = created_id(&c.handle(clip(request())));
    web_event(&mut c, WebEvent::Created { id });
    c.set_now_unix_ms(1999);
    assert_reply(&c.handle(clip(request())), ErrCode::Declined);
}

#[test]
fn t64_created_acks_and_persists_once() {
    let mut c = running(true, true);
    let id = created_id(&c.handle(clip(request())));
    let commands = web_event(&mut c, WebEvent::Created { id });
    assert!(matches!(commands.as_slice(), [
        AppCommand::Web(WebCommand::ReplyIngress { conn: CONN, reply: ClipReply::Ack { widget_id, req_id, .. } }),
        AppCommand::PersistWidgets(widgets), AppCommand::UpdateTray(_)
    ] if *widget_id == id.to_string() && req_id == "request-42" && widgets.len() == 1));
    assert!(c.state().web.pending_clips.is_empty());
    assert!(web_event(&mut c, WebEvent::Created { id }).is_empty());
}

#[test]
fn t65_create_failed_rolls_back_registry_and_replies() {
    let mut c = running(true, true);
    let id = created_id(&c.handle(clip(request())));
    let commands = web_event(
        &mut c,
        WebEvent::CreateFailed {
            id,
            error: WebErrorInfo {
                message: "Engine failure".into(),
            },
        },
    );
    assert_reply(&commands, ErrCode::EngineFailed);
    assert!(commands
        .iter()
        .any(|cmd| matches!(cmd, AppCommand::Toast(ToastKind::Error, _))));
    assert!(commands
        .iter()
        .any(|cmd| matches!(cmd, AppCommand::UpdateTray(_))));
    assert!(c.state().widgets().get(id).is_none() && c.state().web.pending_clips.is_empty());
}

#[test]
fn t66_refresh_cookies_only_reaches_matching_hosts() {
    let mut different = widget(3);
    let mut other_spec = spec();
    other_spec.url = pinlet_core::web::WebUrl::parse("https://other.test").unwrap();
    if let pinlet_core::widget::WidgetMode::Live(pinlet_core::widget::LiveSource::WebClip(clip)) =
        &mut different.mode
    {
        **clip = other_spec;
    }
    let mut c = from_widgets(vec![widget(1), widget(2), different], true);
    let refresh = |url: &str| -> RefreshCookiesRequest {
        serde_json::from_value(json!({
        "v":1, "req_id":"refresh", "url":url, "cookies":[
            {"name":"theme","value":"sample","domain":"example.test","path":"/","secure":true,"http_only":false}
        ]
    })).unwrap()
    };
    let commands = web_event(
        &mut c,
        WebEvent::CookieRefreshRequested {
            conn: CONN,
            req: Box::new(refresh("https://example.test")),
        },
    );
    assert!(matches!(commands.as_slice(), [
        AppCommand::Web(WebCommand::SyncCookies { id: WidgetId(1), cookies: first }),
        AppCommand::Web(WebCommand::SyncCookies { id: WidgetId(2), cookies: second }),
        AppCommand::Web(WebCommand::ReplyIngress { conn: CONN, reply: ClipReply::RefreshAck { count: 2, .. } })
    ] if first.len() == 1 && second.len() == 1));
    let commands = web_event(
        &mut c,
        WebEvent::CookieRefreshRequested {
            conn: CONN,
            req: Box::new(refresh("https://unknown.test")),
        },
    );
    assert_reply(&commands, ErrCode::Invalid);
}

#[test]
fn t67_companion_settings_change_routes_before_persisting() {
    let mut c = running(true, false);
    for enabled in [true, false] {
        let mut config = c.state().config().clone();
        config.web.companion.enabled = enabled;
        let commands = c.handle(AppEvent::SettingsChanged(Box::new(config)));
        assert!(
            matches!(&commands[..2], [AppCommand::Web(WebCommand::SetCompanion { enabled: actual }),
            AppCommand::PersistConfig(cfg)] if *actual == enabled && cfg.web.companion.enabled == enabled)
        );
    }
}

#[test]
fn t68_companion_state_updates_open_settings_and_deduplicates_errors() {
    let mut c = running(true, true);
    c.handle(AppEvent::Tray(TrayCommand::OpenSettings));
    let event = WebEvent::CompanionState(CompanionState::Error("Companion stopped".into()));
    let first = web_event(&mut c, event.clone());
    assert!(matches!(
        first.as_slice(),
        [
            AppCommand::Toast(ToastKind::Error, _),
            AppCommand::UpdateSettingsWidgets(_)
        ]
    ));
    assert!(matches!(
        web_event(&mut c, event).as_slice(),
        [AppCommand::UpdateSettingsWidgets(_)]
    ));
    assert_eq!(
        c.state().web.companion,
        CompanionState::Error("Companion stopped".into())
    );
}
