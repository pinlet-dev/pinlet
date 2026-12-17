//! Unit tests for Pinlet v2.4 decoupled architecture:
//! - Per-browser UIA address-bar profile matching & URL normalization
//! - Locked-viewport DirectComposition visual proportional scaling & inverse hit-testing
//! - Dual save directory configuration (screenshots vs recordings)
//! - Decoupled screenshot / recording / WebView2 state machine & interactive mode switching
//! - All 9 language tables cover every v2.4 string

use std::path::PathBuf;

use pinlet_core::{
    config::AppConfig,
    controller::{
        AppCommand, AppController, AppEvent, ExportOutcome, ExportTarget, NotificationCard,
        PlatformCapabilities, RecordingTarget, SelectionOutcome, TrayCommand, WebCommand, WebEvent,
    },
    geometry::{MonitorId, MonitorInfo, PhysPoint, PhysSize, ScreenRect, VirtualDesktop},
    hotkey::{HotkeyAction, Modifiers},
    i18n::AppLanguage,
    web::{
        input_mode::{
            next_mode, EnterVia, ExitReason, InputCtx, InputEffect, ModeRequest, WebInputMode,
        },
        portal::{client_to_webview, compute_locked_visual},
        select_address_bar_url, AddressBarCandidate, BrowserKind, BrowserProfile, CssRect,
        SourceViewport, WebUrl,
    },
    widget::Interaction,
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
        ..Default::default()
    });
    ctrl.handle(AppEvent::Boot {
        autostart_launch: false,
    });
    ctrl
}

#[test]
fn v24_per_browser_profiles_extract_and_normalize_urls_and_block_internal_pages() {
    let chrome = BrowserProfile::detect("Chrome_WidgetWin_1", Some("chrome.exe")).unwrap();
    let edge = BrowserProfile::detect("Chrome_WidgetWin_1", Some("msedge.exe")).unwrap();
    let brave = BrowserProfile::detect("Chrome_WidgetWin_1", Some("brave.exe")).unwrap();
    let firefox = BrowserProfile::detect("MozillaWindowClass", Some("firefox.exe")).unwrap();

    assert_eq!(chrome.kind, BrowserKind::Chrome);
    assert_eq!(edge.kind, BrowserKind::Edge);
    assert_eq!(brave.kind, BrowserKind::Brave);
    assert_eq!(firefox.kind, BrowserKind::Firefox);
    assert!(firefox.renderer_child_class.is_none());
    assert_eq!(
        chrome.renderer_child_class,
        Some("Chrome_RenderWidgetHostHWND")
    );

    // Chrome: prioritizes AutomationId "view_1012" over page input edits and prepends https://.
    let chrome_candidates = vec![
        AddressBarCandidate {
            automation_id: "search-input".into(),
            class_name: "".into(),
            name: "Search".into(),
            value: "other.example.com".into(),
        },
        AddressBarCandidate {
            automation_id: "view_1012".into(),
            class_name: "OmniboxViewViews".into(),
            name: "Address and search bar".into(),
            value: "docs.rs/windows/latest".into(),
        },
    ];
    assert_eq!(
        select_address_bar_url(&chrome, &chrome_candidates)
            .unwrap()
            .as_str(),
        "https://docs.rs/windows/latest"
    );

    // Edge: rejects `edge://settings` immediately even if an in-page Edit contains an http URL.
    let edge_internal = vec![
        AddressBarCandidate {
            automation_id: "view_1022".into(),
            class_name: "OmniboxViewViews".into(),
            name: "地址和搜索栏".into(),
            value: "edge://settings/profiles".into(),
        },
        AddressBarCandidate {
            automation_id: "some-page-field".into(),
            class_name: "".into(),
            name: "Homepage".into(),
            value: "https://should-not-be-picked.example".into(),
        },
    ];
    assert_eq!(select_address_bar_url(&edge, &edge_internal), None);

    // Brave: normalizes localhost with http://.
    let brave_local = vec![AddressBarCandidate {
        automation_id: "view_1012".into(),
        class_name: "OmniboxViewViews".into(),
        name: "Address and search bar".into(),
        value: "localhost:5173/monitor".into(),
    }];
    assert_eq!(
        select_address_bar_url(&brave, &brave_local)
            .unwrap()
            .as_str(),
        "http://localhost:5173/monitor"
    );

    // Firefox: matches AutomationId "urlbar-input" and rejects about:preferences.
    let ff_web = vec![AddressBarCandidate {
        automation_id: "urlbar-input".into(),
        class_name: "".into(),
        name: "Search with Google or enter address".into(),
        value: "mozilla.org/en-US".into(),
    }];
    assert_eq!(
        select_address_bar_url(&firefox, &ff_web).unwrap().as_str(),
        "https://mozilla.org/en-US"
    );
    let ff_internal = vec![AddressBarCandidate {
        automation_id: "urlbar-input".into(),
        class_name: "".into(),
        name: "Search with Google or enter address".into(),
        value: "about:preferences".into(),
    }];
    assert_eq!(select_address_bar_url(&firefox, &ff_internal), None);
}

#[test]
fn v24_locked_visual_scaling_and_inverse_mouse_mapping_never_reflow() {
    let viewport = SourceViewport {
        width_css: 1600,
        height_css: 900,
        dpr: 1.5,
        scrollbar_w_css: 0,
    };
    let region = CssRect {
        x: 200.0,
        y: 100.0,
        w: 400.0,
        h: 200.0,
    };
    let locked_k = 1.5;
    // Initial region physical size: w = 600, h = 300; origin (x0, y0) = (300, 150).
    let base = compute_locked_visual(viewport, region, PhysSize::new(600, 300), locked_k);
    assert_eq!(base.render_k, 1.5);
    assert_eq!(base.bounds, PhysSize::new(2400, 1350));
    assert_eq!(base.offset, PhysPoint { x: -300, y: -150 });
    assert!((base.visual_scale - 1.0).abs() < 1e-5);

    // Resize to half size (300 x 150) -> s = min(300/600, 150/300) = 0.5, bounds LOCKED!
    let shrunk = compute_locked_visual(viewport, region, PhysSize::new(300, 150), locked_k);
    assert_eq!(shrunk.render_k, base.render_k);
    assert_eq!(shrunk.bounds, base.bounds);
    assert_eq!(shrunk.offset, base.offset);
    assert!((shrunk.visual_scale - 0.5).abs() < 1e-5);

    // Inverse mouse hit-test: view_x = widget_x / s + x0, view_y = widget_y / s + y0.
    // widget = (50, 25), s = 0.5, x0 = 300, y0 = 150 => view = (100 + 300, 50 + 150) = (400, 200).
    assert_eq!(
        client_to_webview(&shrunk, PhysPoint { x: 50, y: 25 }),
        PhysPoint { x: 400, y: 200 }
    );

    // Non-proportional client (900 x 360) -> s = min(900/600, 360/300) = min(1.5, 1.2) = 1.2!
    let fitted = compute_locked_visual(viewport, region, PhysSize::new(900, 360), locked_k);
    assert_eq!(fitted.bounds, base.bounds);
    assert!((fitted.visual_scale - 1.2).abs() < 1e-5);
    assert_eq!(
        client_to_webview(&fitted, PhysPoint { x: 120, y: 60 }),
        PhysPoint { x: 400, y: 200 }
    );
}

#[test]
fn v24_dual_save_directories_route_screenshots_and_recordings_independently() {
    let mut cfg: AppConfig = toml::from_str(
        r#"
[export]
save_dir = 'D:\Captures\Screenshots'
format = "png"
[recording]
save_dir = 'D:\Captures\Videos'
fps = "fps60"
"#,
    )
    .unwrap();
    assert_eq!(
        cfg.export.save_dir,
        Some(PathBuf::from(r"D:\Captures\Screenshots"))
    );
    assert_eq!(
        cfg.recording.save_dir,
        Some(PathBuf::from(r"D:\Captures\Videos"))
    );

    let mut ctrl = running_controller(cfg.clone());
    // 1. Regular screenshot copies AND saves to export.save_dir (no widget created).
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginSelection));
    let shot_cmds = ctrl.handle(AppEvent::Selection(SelectionOutcome::StaticPin {
        monitor: MonitorId(1),
        rect: ScreenRect::new(10, 20, 300, 200),
        modifiers: Modifiers::empty(),
    }));
    assert!(ctrl.state().widgets().is_empty());
    assert!(matches!(
        shot_cmds.as_slice(),
        [
            AppCommand::Export(copy_req),
            AppCommand::Export(file_req),
        ] if copy_req.target == ExportTarget::Clipboard
            && matches!(
                &file_req.target,
                ExportTarget::File { dir: Some(dir), .. }
                    if dir == &PathBuf::from(r"D:\Captures\Screenshots")
            )
    ));
    let file_req_id = match &shot_cmds[1] {
        AppCommand::Export(req) => req.request_id,
        _ => unreachable!(),
    };
    let card = ctrl.handle(AppEvent::ExportFinished {
        request_id: file_req_id,
        result: Ok(ExportOutcome::File(PathBuf::from(
            r"D:\Captures\Screenshots\shot.png",
        ))),
    });
    assert!(matches!(
        card.as_slice(),
        [AppCommand::ShowNotificationCard(
            NotificationCard::ScreenshotSaved { path }
        )] if path == &PathBuf::from(r"D:\Captures\Screenshots\shot.png")
    ));

    // 2. Recording saves to recording.save_dir and shows RecordingSaved card.
    let rec_start = ctrl.handle(AppEvent::Tray(TrayCommand::RecordFullScreen));
    assert!(matches!(
        rec_start.as_slice(),
        [AppCommand::StartRecording {
            target: RecordingTarget::FullScreenAtCursor,
            dir: Some(dir),
            ..
        }] if dir == &PathBuf::from(r"D:\Captures\Videos")
    ));
    let rec_done = ctrl.handle(AppEvent::RecordingFinished(Ok(PathBuf::from(
        r"D:\Captures\Videos\rec.mp4",
    ))));
    assert!(matches!(
        rec_done.as_slice(),
        [AppCommand::ShowNotificationCard(
            NotificationCard::RecordingSaved { path }
        )] if path == &PathBuf::from(r"D:\Captures\Videos\rec.mp4")
    ));

    // Legacy TOML without recording.save_dir deserializes with None.
    cfg = toml::from_str("[recording]\nfps = \"fps30\"\n").unwrap();
    assert_eq!(cfg.recording.save_dir, None);
}

#[test]
fn v24_interactive_mode_transitions_support_toolbar_hotkey_and_ime_escape_guard() {
    let ctx_normal = InputCtx {
        interaction: Interaction::Normal,
        visible: true,
        health_ok: true,
        ime_composing: false,
        other_interactive: None,
    };
    // Enter via hover toolbar button or Ctrl+Alt+I hotkey.
    for via in [EnterVia::Toolbar, EnterVia::Hotkey] {
        let (mode, effects) = next_mode(WebInputMode::Pin, ModeRequest::Enter(via), &ctx_normal);
        assert_eq!(mode, WebInputMode::Interactive);
        assert_eq!(
            effects,
            vec![
                InputEffect::DropNoActivate,
                InputEffect::RequestForeground,
                InputEffect::FocusWeb,
                InputEffect::GlowOn,
            ]
        );
    }

    // Esc is suppressed while IME composition is active (e.g. Chinese pinyin candidate selection).
    let ctx_ime = InputCtx {
        ime_composing: true,
        ..ctx_normal
    };
    let (mode, effects) = next_mode(
        WebInputMode::Interactive,
        ModeRequest::Exit(ExitReason::EscKey),
        &ctx_ime,
    );
    assert_eq!(mode, WebInputMode::Interactive);
    assert!(effects.is_empty());

    // Esc exits once IME composition ends; FocusLost exits without restoring previous foreground.
    let (mode, effects) = next_mode(
        WebInputMode::Interactive,
        ModeRequest::Exit(ExitReason::EscKey),
        &ctx_normal,
    );
    assert_eq!(mode, WebInputMode::Pin);
    assert!(effects.contains(&InputEffect::RestoreNoActivate));
    assert!(effects.contains(&InputEffect::RestorePreviousForeground));

    let (mode, effects) = next_mode(
        WebInputMode::Interactive,
        ModeRequest::Exit(ExitReason::FocusLost),
        &ctx_normal,
    );
    assert_eq!(mode, WebInputMode::Pin);
    assert!(effects.contains(&InputEffect::RestoreNoActivate));
    assert!(!effects.contains(&InputEffect::RestorePreviousForeground));
}

#[test]
fn v24_url_prompt_cancel_and_submit_flow() {
    let mut ctrl = running_controller(AppConfig::default());
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    ctrl.handle(AppEvent::Web(WebEvent::BrowserProbed(None)));
    let prompt = ctrl.handle(AppEvent::Web(WebEvent::ClipboardText(None)));
    assert!(matches!(
        prompt.as_slice(),
        [AppCommand::Web(WebCommand::PromptWebUrl)]
    ));
    // Cancelling URL prompt allows triggering Ctrl+Alt+W again cleanly.
    assert!(ctrl
        .handle(AppEvent::Web(WebEvent::UrlPromptCancelled))
        .is_empty());
    let again = ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    assert!(matches!(
        again.as_slice(),
        [AppCommand::Web(WebCommand::ProbeActiveBrowser)]
    ));
    // Valid URL submission opens WebView2 picker.
    ctrl.handle(AppEvent::Web(WebEvent::BrowserProbed(None)));
    ctrl.handle(AppEvent::Web(WebEvent::ClipboardText(None)));
    let url = WebUrl::parse("https://news.ycombinator.com").unwrap();
    let pick = ctrl.handle(AppEvent::Web(WebEvent::UrlPromptSubmitted(url.clone())));
    assert!(matches!(
        pick.as_slice(),
        [AppCommand::Web(WebCommand::BeginPicker { url: chosen })] if *chosen == url
    ));
}

#[test]
fn v24_all_nine_languages_supply_nonempty_v24_strings() {
    assert_eq!(AppLanguage::ALL.len(), 9);
    for lang in AppLanguage::ALL {
        let s = lang.resolve(Some("en-US")).strings();
        for value in [
            s.screenshot_folder,
            s.recording_folder,
            s.default_recording_folder,
            s.change_folder,
            s.open_folder,
            s.url_prompt_title,
            s.url_prompt_hint,
            s.url_prompt_confirm,
            s.url_prompt_invalid,
            s.screenshot_saved_title,
            s.screenshot_saved_hint,
            s.recording_saved_title,
            s.open_folder_locate,
            s.play_preview,
            s.web_toolbar_edit,
            s.web_toolbar_lock,
            s.web_toolbar_refresh,
            s.web_toolbar_close,
        ] {
            assert!(!value.is_empty(), "empty v2.4 translation for {lang:?}");
        }
    }
}
