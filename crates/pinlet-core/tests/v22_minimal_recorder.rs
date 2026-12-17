//! Unit tests for Pinlet v2.2 minimal UX, zero-extension browser capture, and native MP4 recorder.

use std::path::PathBuf;

use pinlet_core::{
    config::{AppConfig, HotkeyConfig},
    controller::{
        ActiveBrowserTarget, AppCommand, AppController, AppEvent, NotificationCard,
        PlatformCapabilities, RecordingTarget, SelectionOutcome, SelectionPurpose, TrayCommand,
        WebCommand, WebEvent,
    },
    geometry::{MonitorId, MonitorInfo, PhysSize, ScreenRect, VirtualDesktop},
    hotkey::HotkeyAction,
    i18n::AppLanguage,
    recording::{
        format_recording_timer, place_recording_bar, RecordingControlAction, RecordingFps,
        RecordingMode, RecordingParams, RecordingValidationError,
    },
    web::{normalize_browser_url, WebUrl},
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

fn running_controller(web_available: bool) -> AppController {
    let mut ctrl = AppController::new(AppConfig::default(), desktop());
    ctrl.set_capabilities(PlatformCapabilities {
        web_widgets: web_available,
        window_bound_capture: true,
        ..Default::default()
    });
    ctrl.handle(AppEvent::Boot {
        autostart_launch: false,
    });
    ctrl
}

#[test]
fn v22_normalize_browser_url_adds_schemes_and_rejects_internal_pages() {
    assert_eq!(
        normalize_browser_url("github.com/rust-lang/rust")
            .unwrap()
            .as_str(),
        "https://github.com/rust-lang/rust"
    );
    assert_eq!(
        normalize_browser_url("chatgpt.com/c/123").unwrap().as_str(),
        "https://chatgpt.com/c/123"
    );
    assert_eq!(
        normalize_browser_url("localhost:3000/dashboard")
            .unwrap()
            .as_str(),
        "http://localhost:3000/dashboard"
    );
    assert_eq!(
        normalize_browser_url("127.0.0.1:8080/api")
            .unwrap()
            .as_str(),
        "http://127.0.0.1:8080/api"
    );
    assert_eq!(
        normalize_browser_url("[::1]:5173").unwrap().as_str(),
        "http://[::1]:5173"
    );
    assert_eq!(
        normalize_browser_url("https://claude.ai/new")
            .unwrap()
            .as_str(),
        "https://claude.ai/new"
    );
    assert_eq!(
        normalize_browser_url("http://example.local/test")
            .unwrap()
            .as_str(),
        "http://example.local/test"
    );

    for blocked in [
        "",
        "edge://settings/appearance",
        "chrome://extensions",
        "file:///C:/Users/test/index.html",
        "about:blank",
        "javascript:alert(1)",
        "brave://flags",
        "how to make coffee",
        "singleword",
    ] {
        assert_eq!(
            normalize_browser_url(blocked),
            None,
            "must reject {blocked:?}"
        );
    }
}

#[test]
fn v22_non_web_or_internal_page_checks_clipboard_then_prompts_url_without_wgc() {
    let mut ctrl = running_controller(true);
    assert!(matches!(
        ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection))
            .as_slice(),
        [AppCommand::Web(WebCommand::ProbeActiveBrowser)]
    ));

    // Non-browser or internal page checks clipboard first (never degrades to WGC screen capture).
    let cmds = ctrl.handle(AppEvent::Web(WebEvent::BrowserProbed(None)));
    assert!(matches!(
        cmds.as_slice(),
        [AppCommand::Web(WebCommand::ReadClipboardForPicker)]
    ));
    assert!(!cmds
        .iter()
        .any(|c| matches!(c, AppCommand::BeginSelection(_))));

    // If clipboard has no valid http(s) URL, open minimal native URL prompt.
    let prompt = ctrl.handle(AppEvent::Web(WebEvent::ClipboardText(Some(
        "not a link".into(),
    ))));
    assert!(matches!(
        prompt.as_slice(),
        [AppCommand::Web(WebCommand::PromptWebUrl)]
    ));

    // Submitting a URL launches the WebView2 picker directly.
    let url = WebUrl::parse("https://example.org/live").unwrap();
    let pick = ctrl.handle(AppEvent::Web(WebEvent::UrlPromptSubmitted(url.clone())));
    assert!(matches!(
        pick.as_slice(),
        [AppCommand::Web(WebCommand::BeginPicker { url: chosen })] if *chosen == url
    ));
}

#[test]
fn v22_probed_browser_selection_inside_viewport_pins_inplace_web_widget() {
    let mut ctrl = running_controller(true);
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    let browser = ActiveBrowserTarget {
        url: WebUrl::parse("https://gemini.google.com/app").unwrap(),
        viewport: ScreenRect::new(0, 88, 1920, 992),
        monitor: MonitorId(1),
        dpr: 1.5,
        title: "Gemini".into(),
    };
    let cmds = ctrl.handle(AppEvent::Web(WebEvent::BrowserProbed(Some(browser))));
    assert!(matches!(
        cmds.as_slice(),
        [AppCommand::BeginSelection(req)]
            if matches!(req.purpose, SelectionPurpose::RealtimeWeb(_))
    ));

    let frame = ScreenRect::new(200, 180, 600, 420);
    let pinned = ctrl.handle(AppEvent::Selection(SelectionOutcome::RealtimeRegion {
        monitor: MonitorId(1),
        rect: frame,
        window_hint: None,
    }));
    assert!(matches!(
        pinned.as_slice(),
        [
            AppCommand::Web(WebCommand::Create(create)),
            AppCommand::PersistWidgets(_),
            AppCommand::UpdateTray(_)
        ] if create.state.frame == frame
            && create.state.web_clip().unwrap().url.as_str() == "https://gemini.google.com/app"
    ));
}

#[test]
fn v22_two_core_hotkeys_and_serde_backward_compatibility() {
    let defaults = HotkeyConfig::default();
    let core = defaults.core_bindings();
    assert_eq!(core.len(), 2);
    assert_eq!(core[0].0, HotkeyAction::BeginSelection);
    assert_eq!(core[0].1.to_string(), "Ctrl+Alt+P");
    assert_eq!(core[1].0, HotkeyAction::BeginWebSelection);
    assert_eq!(core[1].1.to_string(), "Ctrl+Alt+W");
    assert!(!core
        .iter()
        .any(|(action, _)| *action == HotkeyAction::ToggleWebInteractive));

    // Legacy v1/v2.1/v2.2 TOML with extra fields (including toggle_web_interactive) still deserializes cleanly.
    let legacy: AppConfig = toml::from_str(
        r#"
[hotkeys]
begin_selection = "Ctrl+Alt+1"
toggle_click_through_all = "Ctrl+Alt+L"
toggle_visibility_all = "Ctrl+Alt+H"
begin_web_selection = "Ctrl+Alt+2"
toggle_web_interactive = "Ctrl+Alt+3"
"#,
    )
    .unwrap();
    assert_eq!(legacy.hotkeys.begin_selection.to_string(), "Ctrl+Alt+1");
    assert_eq!(legacy.hotkeys.begin_web_selection.to_string(), "Ctrl+Alt+2");
    assert_eq!(
        legacy.hotkeys.toggle_web_interactive.to_string(),
        "Ctrl+Alt+3"
    );

    // v2.2 alias names also deserialize cleanly.
    let aliases: AppConfig = toml::from_str(
        r#"
[hotkeys]
capture_region = "Ctrl+Alt+A"
realtime_capture = "Ctrl+Alt+S"
toggle_interactive = "Ctrl+Alt+D"
[recording]
fps = "fps60"
"#,
    )
    .unwrap();
    assert_eq!(aliases.hotkeys.begin_selection.to_string(), "Ctrl+Alt+A");
    assert_eq!(
        aliases.hotkeys.begin_web_selection.to_string(),
        "Ctrl+Alt+S"
    );
    assert_eq!(
        aliases.hotkeys.toggle_web_interactive.to_string(),
        "Ctrl+Alt+D"
    );
    assert_eq!(aliases.recording.fps, RecordingFps::Fps60);
}

#[test]
fn v22_mp4_recording_validation_layout_and_controller_lifecycle() {
    let monitor = ScreenRect::new(0, 0, 1920, 1080);
    let odd_region = RecordingMode::Region {
        monitor: MonitorId(1),
        rect: ScreenRect::new(101, 203, 801, 603),
    };
    let params = RecordingParams::validate(
        odd_region,
        monitor,
        RecordingFps::Fps60,
        PathBuf::from("capture.mp4"),
    )
    .unwrap();
    assert_eq!(params.width % 2, 0);
    assert_eq!(params.height % 2, 0);
    assert_eq!(params.width, 800);
    assert_eq!(params.height, 602);
    assert_eq!(params.fps, 60);
    assert!(params.bitrate_bps >= 2_000_000 && params.bitrate_bps <= 24_000_000);

    assert_eq!(
        RecordingParams::validate(
            RecordingMode::Region {
                monitor: MonitorId(1),
                rect: ScreenRect::new(0, 0, 10, 10),
            },
            monitor,
            RecordingFps::Fps30,
            PathBuf::from("small.mp4"),
        ),
        Err(RecordingValidationError::TooSmall)
    );

    assert_eq!(format_recording_timer(0), "00:00");
    assert_eq!(format_recording_timer(125_000), "02:05");

    let bar = place_recording_bar(
        RecordingMode::FullScreen {
            monitor: MonitorId(1),
            rect: monitor,
        },
        monitor,
        PhysSize::new(280, 38),
        10,
    );
    assert_eq!(bar.y, 10);
    assert_eq!(bar.x, (1920 - 280) / 2);

    let mut ctrl = running_controller(true);
    let start = ctrl.handle(AppEvent::Tray(TrayCommand::RecordFullScreen));
    assert!(matches!(
        start.as_slice(),
        [AppCommand::StartRecording {
            target: RecordingTarget::FullScreenAtCursor,
            fps: RecordingFps::Fps30,
            ..
        }]
    ));
    let pause = ctrl.handle(AppEvent::RecordingControl(
        RecordingControlAction::TogglePause,
    ));
    assert!(matches!(
        pause.as_slice(),
        [AppCommand::ControlRecording(
            RecordingControlAction::TogglePause
        )]
    ));
    let done = ctrl.handle(AppEvent::RecordingFinished(Ok(PathBuf::from("demo.mp4"))));
    assert!(matches!(
        done.as_slice(),
        [AppCommand::ShowNotificationCard(
            NotificationCard::RecordingSaved { path }
        )] if path == &PathBuf::from("demo.mp4")
    ));
}

#[test]
fn v22_all_nine_languages_supply_nonempty_v22_strings() {
    assert_eq!(AppLanguage::ALL.len(), 9);
    for lang in AppLanguage::ALL {
        let s = lang.resolve(Some("en-US")).strings();
        for value in [
            s.general,
            s.hotkeys,
            s.recording_export,
            s.about,
            s.hotkey_capture_region,
            s.hotkey_realtime_capture,
            s.hotkey_toggle_interactive,
            s.recording_fps,
            s.tray_capture_region,
            s.tray_realtime_capture,
            s.tray_record_region,
            s.tray_record_fullscreen,
            s.toolbar_capture,
            s.toolbar_record_region,
            s.toolbar_record_fullscreen,
            s.rec_pause,
            s.rec_resume,
            s.rec_stop_save,
            s.rec_cancel,
            s.rec_saved_to,
            s.rec_failed,
            s.rec_cancelled,
            s.annotating_badge,
        ] {
            assert!(!value.is_empty(), "empty translation for {lang:?}");
        }
    }
}
