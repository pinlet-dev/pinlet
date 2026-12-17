//! Unit tests for independent WebView2 audio playback and mute state control:
//! - Built-in search/preview workbench defaults to unmuted (`is_muted == false`)
//! - External browser direct capture defaults to muted (`is_muted == true`)
//! - Desktop web widgets cropped from the preview workbench inherit its `is_muted` state
//! - Right-click audio toggle flips mute state independently per widget and persists cleanly
//! - All 9 language tables supply localized "Enable sound" / "Mute" menu labels

use pinlet_core::{
    config::AppConfig,
    controller::{
        ActiveBrowserTarget, AppCommand, AppController, AppEvent, ForegroundTarget,
        PlatformCapabilities, SelectionOutcome, WebCommand, WebEvent, WebWidgetAction,
        WidgetAction, WidgetEvent,
    },
    geometry::{MonitorId, MonitorInfo, PhysPoint, PhysSize, ScreenRect, VirtualDesktop},
    hotkey::{HotkeyAction, Modifiers},
    i18n::AppLanguage,
    web::{
        picker::{HandoffToken, PickerGeometry, PickerMachine, PickerOutcome},
        ClipOrigin, ClipStrategy, CookiePolicy, CssPoint, CssRect, ScrollbarPolicy, SourceViewport,
        UserAgentKind, WebClipSpec, WebUrl,
    },
    widget::{
        persist::{PersistedState, PersistedWidget},
        WidgetId,
    },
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
        ..Default::default()
    });
    ctrl.handle(AppEvent::Boot {
        autostart_launch: false,
    });
    ctrl
}

fn picker_clip(muted: bool) -> WebClipSpec {
    WebClipSpec {
        url: WebUrl::parse("https://www.youtube.com/watch?v=dQw4w9WgXcQ").unwrap(),
        viewport: SourceViewport {
            width_css: 1280,
            height_css: 720,
            dpr: 1.0,
            scrollbar_w_css: 0,
        },
        region: CssRect {
            x: 100.0,
            y: 80.0,
            w: 640.0,
            h: 360.0,
        },
        scroll: CssPoint::default(),
        strategy: ClipStrategy::VisualOffset,
        scrollbar: ScrollbarPolicy::TransparentGutter,
        cookie_policy: CookiePolicy::Off,
        origin: ClipOrigin::Picker,
        muted,
        reload_every_s: None,
        user_agent: UserAgentKind::Desktop,
        title_hint: "Video".into(),
        hide_selectors: Vec::new(),
    }
}

fn create_external_browser_widget(ctrl: &mut AppController) -> WidgetId {
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    let browser = ActiveBrowserTarget {
        url: WebUrl::parse("https://www.bilibili.com/video/BV1xx411c7mD").unwrap(),
        viewport: ScreenRect::new(0, 88, 1920, 992),
        monitor: MonitorId(1),
        dpr: 1.0,
        title: "Bilibili".into(),
    };
    ctrl.handle(AppEvent::Web(WebEvent::ForegroundProbed(
        ForegroundTarget::BrowserWeb(browser),
    )));
    let cmds = ctrl.handle(AppEvent::Selection(SelectionOutcome::RealtimeRegion {
        monitor: MonitorId(1),
        rect: ScreenRect::new(100, 140, 640, 360),
        window_hint: None,
    }));
    let create = cmds
        .iter()
        .find_map(|cmd| match cmd {
            AppCommand::Web(WebCommand::Create(create)) => Some(create),
            _ => None,
        })
        .expect("external browser capture must create web widget");
    assert!(create.state.is_muted);
    assert!(create.state.web_clip().unwrap().muted);
    let id = create.state.id;
    ctrl.handle(AppEvent::Web(WebEvent::Created { id }));
    id
}

fn create_picker_widget(ctrl: &mut AppController, workbench_muted: bool) -> WidgetId {
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    ctrl.handle(AppEvent::Web(WebEvent::ForegroundProbed(
        ForegroundTarget::BuiltInBrowser { initial_url: None },
    )));
    assert!(!ctrl.state().web.picker_is_muted);

    let cmds = ctrl.handle(AppEvent::Web(WebEvent::PickerOutcome(
        PickerOutcome::Completed {
            clip: Box::new(picker_clip(workbench_muted)),
            frame: ScreenRect::new(120, 120, 640, 360),
            k0: 1.0,
            handoff: Some(HandoffToken(1)),
            modifiers: Modifiers::empty(),
        },
    )));
    let create = cmds
        .iter()
        .find_map(|cmd| match cmd {
            AppCommand::Web(WebCommand::Create(create)) => Some(create),
            _ => None,
        })
        .expect("picker outcome must create web widget");
    assert_eq!(create.state.is_muted, workbench_muted);
    assert_eq!(create.state.web_clip().unwrap().muted, workbench_muted);
    let id = create.state.id;
    ctrl.handle(AppEvent::Web(WebEvent::Created { id }));
    id
}

#[test]
fn builtin_workbench_defaults_to_unmuted_audio() {
    let geometry = PickerGeometry {
        toolbar_h: 46,
        viewport_origin: PhysPoint { x: 0, y: 46 },
        viewport_phys: PhysSize::new(1280, 720),
        monitor_scale: 1.0,
    };
    let mut machine = PickerMachine::new(geometry);
    assert!(!machine.is_muted());
    machine.set_muted(true);
    assert!(machine.is_muted());

    let mut ctrl = running_controller();
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    ctrl.handle(AppEvent::Web(WebEvent::ForegroundProbed(
        ForegroundTarget::BuiltInBrowser { initial_url: None },
    )));
    assert!(!ctrl.state().web.picker_is_muted);
}

#[test]
fn external_browser_capture_defaults_to_muted_while_picker_inherits_workbench_mute_state() {
    let mut ctrl = running_controller();
    // Default config has mute_by_default == true.
    assert!(ctrl.state().config().web.mute_by_default);

    // 1. Direct external browser capture defaults to muted (`is_muted == true`).
    let external_id = create_external_browser_widget(&mut ctrl);
    let external = ctrl.state().widgets().get(external_id).unwrap();
    assert!(external.is_muted);
    assert!(external.web_clip().unwrap().muted);

    // 2. Cropping from unmuted preview workbench inherits `is_muted == false`.
    let unmuted_picker_id = create_picker_widget(&mut ctrl, false);
    let from_unmuted = ctrl.state().widgets().get(unmuted_picker_id).unwrap();
    assert!(!from_unmuted.is_muted);
    assert!(!from_unmuted.web_clip().unwrap().muted);

    // 3. Cropping from a muted preview workbench inherits `is_muted == true`.
    let muted_picker_id = create_picker_widget(&mut ctrl, true);
    let from_muted = ctrl.state().widgets().get(muted_picker_id).unwrap();
    assert!(from_muted.is_muted);
    assert!(from_muted.web_clip().unwrap().muted);
}

#[test]
fn toggle_mute_switches_independently_emits_set_muted_and_persists() {
    let mut ctrl = running_controller();
    let id1 = create_external_browser_widget(&mut ctrl);
    let id2 = create_picker_widget(&mut ctrl, false);

    assert!(ctrl.state().widgets().get(id1).unwrap().is_muted);
    assert!(!ctrl.state().widgets().get(id2).unwrap().is_muted);

    // Enable sound on widget 1 -> muted becomes false; widget 2 stays untouched.
    let unmute_cmds = ctrl.handle(AppEvent::Widget {
        id: id1,
        event: WidgetEvent::ContextAction(WidgetAction::Web(WebWidgetAction::ToggleMute)),
    });
    assert!(matches!(
        unmute_cmds.as_slice(),
        [
            AppCommand::Web(WebCommand::SetMuted { id, muted: false }),
            AppCommand::PersistWidgets(_),
        ] if *id == id1
    ));
    assert!(!ctrl.state().widgets().get(id1).unwrap().is_muted);
    assert!(
        !ctrl
            .state()
            .widgets()
            .get(id1)
            .unwrap()
            .web_clip()
            .unwrap()
            .muted
    );
    assert!(!ctrl.state().widgets().get(id2).unwrap().is_muted);

    // Mute widget 2 -> muted becomes true; widget 1 stays unmuted.
    let mute_cmds = ctrl.handle(AppEvent::Widget {
        id: id2,
        event: WidgetEvent::ContextAction(WidgetAction::Web(WebWidgetAction::ToggleMute)),
    });
    assert!(matches!(
        mute_cmds.as_slice(),
        [
            AppCommand::Web(WebCommand::SetMuted { id, muted: true }),
            AppCommand::PersistWidgets(_),
        ] if *id == id2
    ));
    assert!(!ctrl.state().widgets().get(id1).unwrap().is_muted);
    assert!(ctrl.state().widgets().get(id2).unwrap().is_muted);
    assert!(
        ctrl.state()
            .widgets()
            .get(id2)
            .unwrap()
            .web_clip()
            .unwrap()
            .muted
    );

    // Persistence round-trip preserves independent `is_muted` states.
    let persisted = PersistedState {
        widgets: ctrl
            .state()
            .widgets()
            .iter()
            .map(PersistedWidget::from)
            .collect(),
        ..Default::default()
    };
    let bytes = persisted.encode_json().unwrap();
    let (decoded, warnings) = PersistedState::decode_json(&bytes).unwrap();
    assert!(warnings.is_empty());
    let restored: Vec<_> = decoded
        .widgets
        .into_iter()
        .map(|entry| entry.into_widget_state(None).unwrap())
        .collect();
    assert_eq!(restored.len(), 2);
    assert!(!restored[0].is_muted);
    assert!(!restored[0].web_clip().unwrap().muted);
    assert!(restored[1].is_muted);
    assert!(restored[1].web_clip().unwrap().muted);
}

#[test]
fn all_nine_languages_supply_nonempty_audio_menu_translations() {
    assert_eq!(AppLanguage::ALL.len(), 9);
    for lang in AppLanguage::ALL {
        let s = lang.resolve(Some("en-US")).strings();
        assert!(
            !s.web_enable_audio.is_empty(),
            "empty web_enable_audio for {lang:?}"
        );
        assert!(
            !s.web_mute_audio.is_empty(),
            "empty web_mute_audio for {lang:?}"
        );
        assert_ne!(
            s.web_enable_audio, s.web_mute_audio,
            "identical audio labels for {lang:?}"
        );
    }

    let zh = AppLanguage::ZhCn.resolve(None).strings();
    assert_eq!(zh.web_enable_audio, "启用声音");
    assert_eq!(zh.web_mute_audio, "静音");

    let en = AppLanguage::EnUs.resolve(None).strings();
    assert_eq!(en.web_enable_audio, "Enable sound");
    assert_eq!(en.web_mute_audio, "Mute");
}
