//! Unit tests for Pinlet v2.5 dual-mode web capture and read-only local window monitor:
//! - Mutually exclusive core widget classification (`WebWidget` vs `WindowMonitor`)
//! - Unified `Ctrl+Alt+W` three-way smart routing (Path A / Path B / Path C)
//! - `WindowMonitor` cloak/uncloak, `EVENT_SYSTEM_FOREGROUND` auto-restore, and freeze-on-close
//! - Browser profile classification excluding Electron desktop apps from Path A
//! - All 9 language tables cover every v2.5 string

use pinlet_core::{
    config::{AppConfig, SourceClosedPolicy},
    controller::{
        ActiveBrowserTarget, AppCommand, AppController, AppEvent, CaptureSource, ForegroundTarget,
        Interactive, PlatformCapabilities, SelectionOutcome, SelectionPurpose, StreamStatus,
        ToastKind, WebCommand, WebEvent, WidgetAction, WidgetEvent, WindowMonitorTarget,
    },
    geometry::{MonitorId, MonitorInfo, ScreenRect, VirtualDesktop},
    hotkey::HotkeyAction,
    i18n::AppLanguage,
    web::{
        classify_address_bar, picker::workbench_frame, AddressBarCandidate, AddressBarMatch,
        BrowserKind, BrowserProfile, WebUrl,
    },
    widget::{DesktopWidgetKind, SourceHealth, WidgetId, WidgetMode, WindowToken},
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

fn create_monitor_widget(ctrl: &mut AppController, token: WindowToken) -> WidgetId {
    assert!(matches!(
        ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection))
            .as_slice(),
        [AppCommand::Web(WebCommand::ProbeActiveBrowser)]
    ));
    let target = WindowMonitorTarget {
        window: token,
        frame: ScreenRect::new(100, 100, 1000, 700),
        monitor: MonitorId(1),
        title: "WeChat".into(),
    };
    let cmds = ctrl.handle(AppEvent::Web(WebEvent::ForegroundProbed(
        ForegroundTarget::LocalWindow(target),
    )));
    assert!(matches!(
        cmds.as_slice(),
        [AppCommand::BeginSelection(req)]
            if matches!(req.purpose, SelectionPurpose::WindowMonitor(_))
    ));
    let selected = ScreenRect::new(200, 200, 400, 300);
    let pinned = ctrl.handle(AppEvent::Selection(SelectionOutcome::RealtimeRegion {
        monitor: MonitorId(1),
        rect: selected,
        window_hint: None,
    }));
    let created_id = pinned
        .iter()
        .find_map(|cmd| match cmd {
            AppCommand::CreateWidget { state, .. } => Some(state.id),
            _ => None,
        })
        .expect("must create WindowMonitor widget");
    assert!(pinned.iter().any(|cmd| matches!(
        cmd,
        AppCommand::StartStream {
            id,
            request,
        } if *id == created_id
            && request.source
                == CaptureSource::Window {
                    window: token,
                    crop: ScreenRect::new(100, 100, 400, 300),
                }
    )));
    assert!(pinned.iter().any(|cmd| matches!(
        cmd,
        AppCommand::Toast(ToastKind::Info, msg) if !msg.is_empty()
    )));
    assert_eq!(
        ctrl.state().desktop_widget_kind(created_id),
        Some(DesktopWidgetKind::WindowMonitor)
    );
    let widget = ctrl.state().widgets().get(created_id).unwrap();
    assert!(widget.lock_aspect);
    assert!(widget.always_on_top);
    created_id
}

#[test]
fn v25_three_way_capture_routing_path_a_browser_creates_independent_web_widget() {
    let mut ctrl = running_controller(AppConfig::default());
    assert!(matches!(
        ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection))
            .as_slice(),
        [AppCommand::Web(WebCommand::ProbeActiveBrowser)]
    ));
    let browser = ActiveBrowserTarget {
        url: WebUrl::parse("https://docs.rs/pinlet").unwrap(),
        viewport: ScreenRect::new(0, 88, 1920, 992),
        monitor: MonitorId(1),
        dpr: 1.0,
        title: "Pinlet Docs".into(),
    };
    let cmds = ctrl.handle(AppEvent::Web(WebEvent::ForegroundProbed(
        ForegroundTarget::BrowserWeb(browser),
    )));
    assert!(matches!(
        cmds.as_slice(),
        [AppCommand::BeginSelection(req)] if matches!(req.purpose, SelectionPurpose::RealtimeWeb(_))
    ));
    assert_eq!(ctrl.state().interactive(), Interactive::Selecting);

    let rect = ScreenRect::new(120, 180, 500, 320);
    let pinned = ctrl.handle(AppEvent::Selection(SelectionOutcome::RealtimeRegion {
        monitor: MonitorId(1),
        rect,
        window_hint: None,
    }));
    let id = pinned
        .iter()
        .find_map(|cmd| match cmd {
            AppCommand::Web(WebCommand::Create(create)) => Some(create.state.id),
            _ => None,
        })
        .expect("Path A must create WebWidget");
    assert_eq!(
        ctrl.state().desktop_widget_kind(id),
        Some(DesktopWidgetKind::WebWidget)
    );
    assert!(!ctrl.state().monitors().contains_key(&id));
    assert!(!pinned
        .iter()
        .any(|cmd| matches!(cmd, AppCommand::StartStream { .. })));
}

#[test]
fn v25_three_way_capture_routing_path_b_opens_builtin_web_window_never_wgc() {
    let mut ctrl = running_controller(AppConfig::default());
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    let cmds = ctrl.handle(AppEvent::Web(WebEvent::ForegroundProbed(
        ForegroundTarget::BuiltInBrowser { initial_url: None },
    )));
    assert!(matches!(
        cmds.as_slice(),
        [AppCommand::Web(WebCommand::BeginBuiltInPicker {
            initial_url: None
        })]
    ));
    assert!(!cmds.iter().any(|cmd| matches!(
        cmd,
        AppCommand::BeginSelection(_) | AppCommand::StartStream { .. }
    )));
}

#[test]
fn v25_window_monitor_cloak_foreground_auto_restore_and_close_cleanup() {
    let mut ctrl = running_controller(AppConfig::default());
    let token = WindowToken(0xBEEF);
    let id = create_monitor_widget(&mut ctrl, token);

    // 1. Toggle cloak -> hides source via DWMWA_CLOAK without stopping stream.
    let hide = ctrl.handle(AppEvent::Widget {
        id,
        event: WidgetEvent::ContextAction(WidgetAction::ToggleSourceCloak),
    });
    assert!(matches!(
        hide.as_slice(),
        [
            AppCommand::SetWindowCloak {
                window,
                cloaked: true
            },
            AppCommand::ApplyWidgetPatch { id: patched, patch }
        ] if *window == token && *patched == id && patch.source_cloaked == Some(true)
    ));
    assert!(ctrl.state().monitors()[&id].source_cloaked);

    // 2. Foreground switches to an unrelated window -> remains cloaked.
    assert!(ctrl
        .handle(AppEvent::ForegroundWindowChanged(WindowToken(0xCAFE)))
        .is_empty());
    assert!(ctrl.state().monitors()[&id].source_cloaked);

    // 3. User switches back to monitored app via taskbar/tray -> auto-uncloaks while staying live.
    let auto_restore = ctrl.handle(AppEvent::ForegroundWindowChanged(token));
    assert!(matches!(
        auto_restore.as_slice(),
        [
            AppCommand::SetWindowCloak {
                window,
                cloaked: false
            },
            AppCommand::ApplyWidgetPatch { id: patched, patch }
        ] if *window == token && *patched == id && patch.source_cloaked == Some(false)
    ));
    assert!(!ctrl.state().monitors()[&id].source_cloaked);
    assert!(ctrl.state().widgets().get(id).unwrap().is_live());

    // 4. Re-cloak, then closing the monitor widget automatically uncloaks the source app.
    ctrl.handle(AppEvent::Widget {
        id,
        event: WidgetEvent::ContextAction(WidgetAction::ToggleSourceCloak),
    });
    let closed = ctrl.handle(AppEvent::Widget {
        id,
        event: WidgetEvent::ContextAction(WidgetAction::Close),
    });
    assert!(closed.iter().any(|cmd| matches!(
        cmd,
        AppCommand::SetWindowCloak {
            window,
            cloaked: false
        } if *window == token
    )));
    assert!(!ctrl.state().monitors().contains_key(&id));
}

#[test]
fn v25_window_monitor_source_closed_freezes_last_frame_with_toast_even_under_close_policy() {
    let mut cfg = AppConfig::default();
    cfg.widget.on_source_closed = SourceClosedPolicy::CloseWidget;
    let mut ctrl = running_controller(cfg);
    let token = WindowToken(0x1234);
    let id = create_monitor_widget(&mut ctrl, token);

    // Fatal WGC failure on a WindowMonitor must NEVER degrade into ScreenRegion capture.
    let fatal = ctrl.handle(AppEvent::Stream {
        id,
        status: StreamStatus::Fatal {
            reason: "wgc failed".into(),
        },
    });
    assert!(!fatal.iter().any(|cmd| matches!(
        cmd,
        AppCommand::StartStream {
            request,
            ..
        } if matches!(request.source, CaptureSource::ScreenRegion { .. })
    )));

    // Source window exits -> stops stream, freezes last frame to Snapshot, shows toast.
    let frozen = ctrl.handle(AppEvent::Stream {
        id,
        status: StreamStatus::SourceClosed,
    });
    assert!(matches!(
        frozen.as_slice(),
        [
            AppCommand::StopStream(stopped),
            AppCommand::ApplyWidgetPatch { id: patched, patch },
            AppCommand::Toast(ToastKind::Info, msg)
        ] if *stopped == id
            && *patched == id
            && patch.mode_snapshot_freeze
            && patch.monitor_frozen == Some(true)
            && patch.source_cloaked == Some(false)
            && !msg.is_empty()
    ));
    let widget = ctrl.state().widgets().get(id).unwrap();
    assert_eq!(widget.mode, WidgetMode::Snapshot);
    assert!(ctrl.state().monitors()[&id].frozen_on_close);
    // Still classified as WindowMonitor after freezing, and cloak toggle is now a no-op.
    assert_eq!(
        ctrl.state().desktop_widget_kind(id),
        Some(DesktopWidgetKind::WindowMonitor)
    );
    assert!(ctrl
        .handle(AppEvent::Widget {
            id,
            event: WidgetEvent::ContextAction(WidgetAction::ToggleSourceCloak),
        })
        .is_empty());
}

#[test]
fn v25_browser_profile_covers_six_mainstream_browsers_and_distinguishes_internal_pages() {
    for (class, exe, expected) in [
        ("Chrome_WidgetWin_1", "chrome.exe", BrowserKind::Chrome),
        ("Chrome_WidgetWin_1", "msedge.exe", BrowserKind::Edge),
        ("Chrome_WidgetWin_1", "brave.exe", BrowserKind::Brave),
        ("Chrome_WidgetWin_1", "vivaldi.exe", BrowserKind::Vivaldi),
        ("Chrome_WidgetWin_1", "arc.exe", BrowserKind::Arc),
        ("MozillaWindowClass", "firefox.exe", BrowserKind::Firefox),
    ] {
        assert_eq!(
            BrowserProfile::detect(class, Some(exe)).unwrap().kind,
            expected
        );
    }
    // Non-browser Electron / local software must NOT be misclassified as browsers.
    for exe in [
        "Code.exe",
        "WeChat.exe",
        "Discord.exe",
        "obs64.exe",
        "vlc.exe",
    ] {
        assert!(BrowserProfile::detect("Chrome_WidgetWin_1", Some(exe)).is_none());
    }

    let edge = BrowserProfile::detect("Chrome_WidgetWin_1", Some("msedge.exe")).unwrap();
    assert_eq!(
        classify_address_bar(
            &edge,
            &[AddressBarCandidate {
                automation_id: "view_1022".into(),
                class_name: "OmniboxViewViews".into(),
                name: "Address and search bar".into(),
                value: "edge://settings".into(),
            }]
        ),
        AddressBarMatch::InternalPage
    );
    assert_eq!(classify_address_bar(&edge, &[]), AddressBarMatch::NotFound);
}

#[test]
fn v25_all_nine_languages_supply_nonempty_v25_strings() {
    assert_eq!(AppLanguage::ALL.len(), 9);
    for lang in AppLanguage::ALL {
        let s = lang.resolve(Some("en-US")).strings();
        for value in [
            s.monitor_hide_source,
            s.monitor_restore_source,
            s.monitor_source_closed_frozen,
            s.monitor_capture_unavailable,
            s.web_enter_interactive,
            s.web_exit_interactive,
            s.web_back,
            s.web_reset_scale,
            s.picker_address_placeholder,
            s.picker_start_title,
            s.picker_start_hint,
            s.picker_step_1_title,
            s.picker_step_1_desc,
            s.picker_step_2_title,
            s.picker_step_2_desc,
            s.picker_step_3_title,
            s.picker_step_3_desc,
            s.picker_quick_sites,
            s.monitor_minimize_tip,
            s.monitor_source_minimized_banner,
        ] {
            assert!(!value.is_empty(), "empty v2.5 translation for {lang:?}");
        }
    }
    let zh = AppLanguage::ZhCn.resolve(None).strings();
    assert_eq!(zh.hotkey_realtime_capture, "实时组件");
    assert_eq!(zh.tray_realtime_capture, "实时组件");
    assert_eq!(zh.web_enter_interactive, "交互模式");
    assert_eq!(zh.web_exit_interactive, "退出交互");

    let en = AppLanguage::EnUs.resolve(None).strings();
    assert_eq!(en.hotkey_realtime_capture, "Live Widget");
    assert_eq!(en.tray_realtime_capture, "Live Widget");
    assert_eq!(en.web_enter_interactive, "Interactive mode");
    assert_eq!(en.web_exit_interactive, "Exit interactive");
}

#[test]
fn v25_workbench_frame_centers_at_82_percent_across_monitors() {
    // Standard 1080p work area (taskbar subtracted).
    let work = ScreenRect::new(0, 0, 1920, 1040);
    let frame = workbench_frame(work);
    assert_eq!(frame.w, 1574);
    assert_eq!(frame.h, 853);
    assert_eq!(frame.x, 173);
    assert_eq!(frame.y, 93);
    assert!(work.contains_rect(&frame));

    // Left secondary monitor with negative X origin.
    let left_monitor = ScreenRect::new(-2560, 0, 2560, 1400);
    let left_frame = workbench_frame(left_monitor);
    assert_eq!(left_frame.w, 2099);
    assert_eq!(left_frame.h, 1148);
    assert_eq!(left_frame.x, -2560 + (2560 - 2099) / 2);
    assert_eq!(left_frame.y, (1400 - 1148) / 2);
    assert!(left_monitor.contains_rect(&left_frame));

    // Tiny work area clamps safely inside bounds without overflow.
    let tiny = ScreenRect::new(10, 20, 500, 300);
    assert_eq!(workbench_frame(tiny), tiny);
}

#[test]
fn v25_window_monitor_tracks_minimized_state_and_restores_cleanly() {
    let mut cfg = AppConfig::default();
    cfg.general.language = AppLanguage::ZhCn;
    let mut ctrl = running_controller(cfg);
    let token = WindowToken(0x4321);
    let id = create_monitor_widget(&mut ctrl, token);
    assert!(!ctrl.state().monitors()[&id].source_minimized);
    assert_eq!(
        ctrl.state().widgets().get(id).unwrap().health,
        SourceHealth::Ok
    );

    // Target HWND becomes iconic (IsIconic == true) -> SourceMinimized patch & state flag.
    let minimized = ctrl.handle(AppEvent::Stream {
        id,
        status: StreamStatus::SourceMinimized,
    });
    assert!(matches!(
        minimized.as_slice(),
        [AppCommand::ApplyWidgetPatch { id: patched, patch }]
            if *patched == id && patch.health == Some(SourceHealth::SourceMinimized)
    ));
    assert!(ctrl.state().monitors()[&id].source_minimized);
    assert_eq!(
        ctrl.state().widgets().get(id).unwrap().health,
        SourceHealth::SourceMinimized
    );

    // Target HWND restored (IsIconic == false) -> SourceRestored clears banner automatically.
    let restored = ctrl.handle(AppEvent::Stream {
        id,
        status: StreamStatus::SourceRestored,
    });
    assert!(matches!(
        restored.as_slice(),
        [AppCommand::ApplyWidgetPatch { id: patched, patch }]
            if *patched == id && patch.health == Some(SourceHealth::Ok)
    ));
    assert!(!ctrl.state().monitors()[&id].source_minimized);
    assert_eq!(
        ctrl.state().widgets().get(id).unwrap().health,
        SourceHealth::Ok
    );
}
