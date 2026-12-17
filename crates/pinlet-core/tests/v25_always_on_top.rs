//! Unit tests for flexible window always-on-top control across:
//! - `GeneralConfig::default_always_on_top` default (`true`) & legacy TOML deserialization
//! - Immediate config persistence when toggled in Settings -> General
//! - Creation inheritance for `WebWidget`, `WindowMonitor`, and the built-in search/preview workbench
//! - Independent per-widget toggling (`WidgetAction::ToggleAlwaysOnTop`) and workbench toggling
//! - Localized strings across all 9 language packs

use pinlet_core::{
    config::AppConfig,
    controller::{
        ActiveBrowserTarget, AppCommand, AppController, AppEvent, ForegroundTarget,
        PlatformCapabilities, SelectionOutcome, WebCommand, WebEvent, WidgetAction, WidgetEvent,
        WindowMonitorTarget,
    },
    geometry::{MonitorId, MonitorInfo, PhysPoint, PhysSize, ScreenRect, VirtualDesktop},
    hotkey::{HotkeyAction, Modifiers},
    i18n::AppLanguage,
    web::{
        picker::{HandoffToken, PickerGeometry, PickerMachine, PickerOutcome},
        ClipOrigin, ClipStrategy, CookiePolicy, CssPoint, CssRect, ScrollbarPolicy, SourceViewport,
        UserAgentKind, WebClipSpec, WebUrl,
    },
    widget::{WidgetId, WindowToken},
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

fn running_controller(config: AppConfig) -> AppController {
    let mut ctrl = AppController::new(config, desktop());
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

fn create_web_widget_path_a(ctrl: &mut AppController) -> WidgetId {
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    let browser = ActiveBrowserTarget {
        url: WebUrl::parse("https://docs.rs/pinlet").unwrap(),
        viewport: ScreenRect::new(0, 88, 1920, 992),
        monitor: MonitorId(1),
        dpr: 1.0,
        title: "Pinlet Docs".into(),
    };
    ctrl.handle(AppEvent::Web(WebEvent::ForegroundProbed(
        ForegroundTarget::BrowserWeb(browser),
    )));
    let cmds = ctrl.handle(AppEvent::Selection(SelectionOutcome::RealtimeRegion {
        monitor: MonitorId(1),
        rect: ScreenRect::new(100, 140, 500, 320),
        window_hint: None,
    }));
    let id = cmds
        .iter()
        .find_map(|cmd| match cmd {
            AppCommand::Web(WebCommand::Create(create)) => Some(create.state.id),
            _ => None,
        })
        .expect("must create WebWidget");
    ctrl.handle(AppEvent::Web(WebEvent::Created { id }));
    id
}

fn create_web_widget_from_workbench(ctrl: &mut AppController) -> WidgetId {
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    ctrl.handle(AppEvent::Web(WebEvent::ForegroundProbed(
        ForegroundTarget::BuiltInBrowser { initial_url: None },
    )));
    let clip = WebClipSpec {
        url: WebUrl::parse("https://example.test/live").unwrap(),
        viewport: SourceViewport {
            width_css: 1280,
            height_css: 720,
            dpr: 1.0,
            scrollbar_w_css: 0,
        },
        region: CssRect {
            x: 80.0,
            y: 60.0,
            w: 480.0,
            h: 300.0,
        },
        scroll: CssPoint::default(),
        strategy: ClipStrategy::VisualOffset,
        scrollbar: ScrollbarPolicy::TransparentGutter,
        cookie_policy: CookiePolicy::Off,
        origin: ClipOrigin::Picker,
        muted: false,
        reload_every_s: None,
        user_agent: UserAgentKind::Desktop,
        title_hint: "Live".into(),
        hide_selectors: Vec::new(),
    };
    let cmds = ctrl.handle(AppEvent::Web(WebEvent::PickerOutcome(
        PickerOutcome::Completed {
            clip: Box::new(clip),
            frame: ScreenRect::new(120, 120, 480, 300),
            k0: 1.0,
            handoff: Some(HandoffToken(1)),
            modifiers: Modifiers::empty(),
        },
    )));
    let id = cmds
        .iter()
        .find_map(|cmd| match cmd {
            AppCommand::Web(WebCommand::Create(create)) => Some(create.state.id),
            _ => None,
        })
        .expect("must create WebWidget from workbench");
    ctrl.handle(AppEvent::Web(WebEvent::Created { id }));
    id
}

fn create_window_monitor(ctrl: &mut AppController, token: WindowToken) -> WidgetId {
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    let target = WindowMonitorTarget {
        window: token,
        frame: ScreenRect::new(100, 100, 1000, 700),
        monitor: MonitorId(1),
        title: "Monitor Target".into(),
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
        .expect("must create WindowMonitor")
}

#[test]
fn default_always_on_top_defaults_to_true_and_deserializes_legacy_and_explicit_toml() {
    assert!(AppConfig::default().general.default_always_on_top);

    // Legacy config.toml omitting `default_always_on_top` keeps default = true.
    let legacy: AppConfig = toml::from_str(
        r#"
schema_version = 2
[general]
autostart = false
"#,
    )
    .unwrap();
    assert!(legacy.general.default_always_on_top);

    // Empty config also defaults to true.
    let empty: AppConfig = toml::from_str("").unwrap();
    assert!(empty.general.default_always_on_top);

    // Explicit false round-trips cleanly.
    let disabled: AppConfig = toml::from_str(
        r#"
[general]
default_always_on_top = false
"#,
    )
    .unwrap();
    assert!(!disabled.general.default_always_on_top);
    let encoded = toml::to_string(&disabled).unwrap();
    assert!(encoded.contains("default_always_on_top = false"));
    let decoded: AppConfig = toml::from_str(&encoded).unwrap();
    assert_eq!(decoded, disabled);
}

#[test]
fn changing_default_always_on_top_persists_config_immediately() {
    let mut ctrl = running_controller(AppConfig::default());
    let mut updated = ctrl.state().config().clone();
    updated.general.default_always_on_top = false;
    let cmds = ctrl.handle(AppEvent::SettingsChanged(Box::new(updated)));
    assert!(cmds.iter().any(|cmd| matches!(
        cmd,
        AppCommand::PersistConfigNow(cfg) if !cfg.general.default_always_on_top
    )));
}

#[test]
fn new_widgets_and_workbench_inherit_default_always_on_top_true_and_false() {
    for expected in [true, false] {
        let mut cfg = AppConfig::default();
        cfg.general.default_always_on_top = expected;
        let mut ctrl = running_controller(cfg);

        // Built-in workbench inherits default_always_on_top when opened.
        ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
        ctrl.handle(AppEvent::Web(WebEvent::ForegroundProbed(
            ForegroundTarget::BuiltInBrowser { initial_url: None },
        )));
        assert_eq!(ctrl.state().web.picker_always_on_top, expected);
        ctrl.handle(AppEvent::Web(WebEvent::PickerOutcome(
            PickerOutcome::Cancelled,
        )));

        // Path A WebWidget inherits default_always_on_top.
        let web_a = create_web_widget_path_a(&mut ctrl);
        assert_eq!(
            ctrl.state().widgets().get(web_a).unwrap().always_on_top,
            expected
        );

        // Path B workbench-created WebWidget inherits default_always_on_top.
        let web_b = create_web_widget_from_workbench(&mut ctrl);
        assert_eq!(
            ctrl.state().widgets().get(web_b).unwrap().always_on_top,
            expected
        );

        // Path C WindowMonitor inherits default_always_on_top in both WidgetState and WindowMonitorState.
        let monitor_id = create_window_monitor(&mut ctrl, WindowToken(0x7001));
        assert_eq!(
            ctrl.state()
                .widgets()
                .get(monitor_id)
                .unwrap()
                .always_on_top,
            expected
        );
        assert_eq!(ctrl.state().monitors()[&monitor_id].always_on_top, expected);
    }
}

#[test]
fn per_widget_toggle_switches_web_widget_and_window_monitor_independently() {
    let mut ctrl = running_controller(AppConfig::default());
    let web_id = create_web_widget_path_a(&mut ctrl);
    let monitor_id = create_window_monitor(&mut ctrl, WindowToken(0x8002));
    assert!(ctrl.state().widgets().get(web_id).unwrap().always_on_top);
    assert!(
        ctrl.state()
            .widgets()
            .get(monitor_id)
            .unwrap()
            .always_on_top
    );
    assert!(ctrl.state().monitors()[&monitor_id].always_on_top);

    // Toggle WebWidget off -> emits ApplyWidgetPatch(always_on_top = Some(false)) without affecting WindowMonitor.
    let web_off = ctrl.handle(AppEvent::Widget {
        id: web_id,
        event: WidgetEvent::ContextAction(WidgetAction::ToggleAlwaysOnTop),
    });
    assert!(web_off.iter().any(|cmd| matches!(
        cmd,
        AppCommand::ApplyWidgetPatch { id, patch }
            if *id == web_id && patch.always_on_top == Some(false)
    )));
    assert!(!ctrl.state().widgets().get(web_id).unwrap().always_on_top);
    assert!(
        ctrl.state()
            .widgets()
            .get(monitor_id)
            .unwrap()
            .always_on_top
    );

    // Toggle WindowMonitor off -> updates both WidgetState and WindowMonitorState.
    let mon_off = ctrl.handle(AppEvent::Widget {
        id: monitor_id,
        event: WidgetEvent::ContextAction(WidgetAction::ToggleAlwaysOnTop),
    });
    assert!(mon_off.iter().any(|cmd| matches!(
        cmd,
        AppCommand::ApplyWidgetPatch { id, patch }
            if *id == monitor_id && patch.always_on_top == Some(false)
    )));
    assert!(
        !ctrl
            .state()
            .widgets()
            .get(monitor_id)
            .unwrap()
            .always_on_top
    );
    assert!(!ctrl.state().monitors()[&monitor_id].always_on_top);

    // Toggle WebWidget back on -> emits ApplyWidgetPatch(always_on_top = Some(true)).
    let web_on = ctrl.handle(AppEvent::Widget {
        id: web_id,
        event: WidgetEvent::ContextAction(WidgetAction::ToggleAlwaysOnTop),
    });
    assert!(web_on.iter().any(|cmd| matches!(
        cmd,
        AppCommand::ApplyWidgetPatch { id, patch }
            if *id == web_id && patch.always_on_top == Some(true)
    )));
    assert!(ctrl.state().widgets().get(web_id).unwrap().always_on_top);
    assert!(
        !ctrl
            .state()
            .widgets()
            .get(monitor_id)
            .unwrap()
            .always_on_top
    );
}

#[test]
fn picker_machine_tracks_and_toggles_always_on_top_runtime_state() {
    let geometry = PickerGeometry {
        toolbar_h: 46,
        viewport_origin: PhysPoint { x: 0, y: 46 },
        viewport_phys: PhysSize::new(1280, 720),
        monitor_scale: 1.0,
    };
    let mut machine = PickerMachine::new(geometry);
    assert!(machine.always_on_top());
    assert!(!machine.toggle_always_on_top());
    assert!(!machine.always_on_top());
    assert!(machine.toggle_always_on_top());
    assert!(machine.always_on_top());
    machine.set_always_on_top(false);
    assert!(!machine.always_on_top());
}

#[test]
fn all_nine_languages_supply_always_on_top_strings() {
    let zh = AppLanguage::ZhCn.resolve(None).strings();
    assert_eq!(zh.default_always_on_top, "小组件默认置顶");
    assert_eq!(zh.window_always_on_top, "窗口置顶");
    assert_eq!(zh.picker_pin_top, "置顶");

    let en = AppLanguage::EnUs.resolve(None).strings();
    assert_eq!(en.default_always_on_top, "Always on top by default");
    assert_eq!(en.window_always_on_top, "Always on top");
    assert_eq!(en.picker_pin_top, "On top");

    for lang in AppLanguage::ALL {
        let s = lang.resolve(Some("en-US")).strings();
        for text in [
            s.default_always_on_top,
            s.window_always_on_top,
            s.picker_pin_top,
        ] {
            assert!(
                !text.is_empty(),
                "empty always-on-top translation for {lang:?}"
            );
        }
    }
}
