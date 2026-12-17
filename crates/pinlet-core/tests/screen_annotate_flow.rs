//! Integration tests for static screen magnification and freehand annotation Phase 1.

use std::path::PathBuf;

use pinlet_core::{
    config::{AppConfig, HotkeyConfig, ImageFormat},
    controller::{
        AppCommand, AppController, AppEvent, ExportOutcome, ExportTarget, Interactive,
        NotificationCard, ScreenAnnotateOutcome, ToastKind,
    },
    geometry::{MonitorId, MonitorInfo, PhysSize, ScreenRect, VirtualDesktop},
    hotkey::{HotkeyAction, HotkeySpec, Key, Modifiers},
    i18n::AppLanguage,
    image::CpuImage,
    widget::WidgetMode,
};

fn desktop() -> VirtualDesktop {
    let bounds = ScreenRect::new(0, 0, 1920, 1080);
    let work = ScreenRect::new(0, 0, 1920, 1040);
    VirtualDesktop {
        monitors: vec![MonitorInfo {
            id: MonitorId(1),
            name: "Primary".into(),
            bounds,
            work_area: work,
            dpi: 96,
            scale: 1.0,
            is_primary: true,
            refresh_hz: 60.0,
        }],
    }
}

fn running_controller(config: AppConfig) -> AppController {
    let mut ctrl = AppController::new(config, desktop());
    ctrl.handle(AppEvent::Boot {
        autostart_launch: false,
    });
    ctrl
}

#[test]
fn hotkey_defaults_serde_compat_and_validation() {
    let defaults = HotkeyConfig::default();
    assert_eq!(defaults.begin_screen_annotate.to_string(), "Ctrl+Alt+Z");
    let active = defaults.active_bindings();
    assert_eq!(active.len(), 3);
    assert_eq!(active[2].0, HotkeyAction::BeginScreenAnnotate);
    assert_eq!(active[2].1.to_string(), "Ctrl+Alt+Z");

    // Existing TOML without `begin_screen_annotate` deserializes with default Ctrl+Alt+Z.
    let parsed: AppConfig =
        toml::from_str("[hotkeys]\nbegin_selection = \"Ctrl+Alt+P\"\n").unwrap();
    assert_eq!(
        parsed.hotkeys.begin_screen_annotate.to_string(),
        "Ctrl+Alt+Z"
    );

    // Invalid global hotkey is repaired back to default Ctrl+Alt+Z.
    let mut broken = AppConfig::default();
    broken.hotkeys.begin_screen_annotate = HotkeySpec {
        modifiers: Modifiers::SHIFT,
        key: Key::Char('Z'),
    };
    let fixed = broken.validated();
    assert_eq!(
        fixed.hotkeys.begin_screen_annotate.to_string(),
        "Ctrl+Alt+Z"
    );
}

#[test]
fn controller_lifecycle_copy_save_pin_cancel_and_display_change() {
    let mut cfg = AppConfig::default();
    cfg.export.save_dir = Some(PathBuf::from(r"D:\Shots"));
    cfg.export.format = ImageFormat::Jpeg;
    cfg.export.jpeg_quality = 85;
    let mut ctrl = running_controller(cfg);

    // Hotkey enters ScreenAnnotating; pressing again cancels cleanly.
    let start = ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginScreenAnnotate));
    assert_eq!(ctrl.state().interactive(), Interactive::ScreenAnnotating);
    assert!(matches!(
        start.as_slice(),
        [AppCommand::BeginScreenAnnotate { .. }]
    ));

    let toggle_off = ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginScreenAnnotate));
    assert_eq!(ctrl.state().interactive(), Interactive::Idle);
    assert!(matches!(
        toggle_off.as_slice(),
        [AppCommand::CancelScreenAnnotate]
    ));

    // Copy outcome exports to clipboard and triggers copy-success toast upon completion.
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginScreenAnnotate));
    let img = Box::new(CpuImage::new_zeroed(PhysSize::new(64, 36)));
    let copy_cmds = ctrl.handle(AppEvent::ScreenAnnotate(ScreenAnnotateOutcome::Copy(img)));
    assert_eq!(ctrl.state().interactive(), Interactive::Idle);
    let copy_req_id = match copy_cmds.as_slice() {
        [AppCommand::Export(req)] if req.target == ExportTarget::Clipboard => req.request_id,
        other => panic!("expected clipboard export, got {other:?}"),
    };
    let toast = ctrl.handle(AppEvent::ExportFinished {
        request_id: copy_req_id,
        result: Ok(ExportOutcome::Clipboard),
    });
    assert!(
        matches!(toast.as_slice(), [AppCommand::Toast(ToastKind::Info, msg)] if !msg.is_empty())
    );

    // Save outcome uses configured format/dir and triggers ScreenshotSaved notification card.
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginScreenAnnotate));
    let img = Box::new(CpuImage::new_zeroed(PhysSize::new(64, 36)));
    let save_cmds = ctrl.handle(AppEvent::ScreenAnnotate(ScreenAnnotateOutcome::Save(img)));
    let save_req_id = match save_cmds.as_slice() {
        [AppCommand::Export(req)]
            if matches!(
                &req.target,
                ExportTarget::File {
                    dir: Some(dir),
                    format: ImageFormat::Jpeg,
                    jpeg_quality: 85,
                } if dir == &PathBuf::from(r"D:\Shots")
            ) =>
        {
            req.request_id
        }
        other => panic!("expected file export, got {other:?}"),
    };
    let card = ctrl.handle(AppEvent::ExportFinished {
        request_id: save_req_id,
        result: Ok(ExportOutcome::File(PathBuf::from(r"D:\Shots\pinlet.jpg"))),
    });
    assert!(matches!(
        card.as_slice(),
        [AppCommand::ShowNotificationCard(
            NotificationCard::ScreenshotSaved { .. }
        )]
    ));

    // Pin outcome creates a topmost static Snapshot widget with matching source_size.
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginScreenAnnotate));
    let img = Box::new(CpuImage::new_zeroed(PhysSize::new(1920, 1080)));
    let pin_cmds = ctrl.handle(AppEvent::ScreenAnnotate(ScreenAnnotateOutcome::Pin {
        monitor: MonitorId(1),
        image: img,
    }));
    assert!(matches!(
        pin_cmds.as_slice(),
        [
            AppCommand::CreateSnapshotWidget { state, image },
            AppCommand::PersistWidgets(_),
            AppCommand::UpdateTray(_),
        ] if state.mode == WidgetMode::Snapshot
            && state.always_on_top
            && state.source_size == PhysSize::new(1920, 1080)
            && image.size == PhysSize::new(1920, 1080)
            && !state.frame.is_empty()
    ));

    // Display change while annotating cancels cleanly.
    ctrl.handle(AppEvent::Hotkey(HotkeyAction::BeginScreenAnnotate));
    assert_eq!(ctrl.state().interactive(), Interactive::ScreenAnnotating);
    let disp = ctrl.handle(AppEvent::DisplaysChanged(desktop()));
    assert_eq!(ctrl.state().interactive(), Interactive::Idle);
    assert!(disp
        .iter()
        .any(|c| matches!(c, AppCommand::CancelScreenAnnotate)));
}

#[test]
fn all_nine_languages_supply_nonempty_screen_annotate_strings() {
    assert_eq!(
        AppLanguage::ZhCn
            .resolve(None)
            .strings()
            .hotkey_screen_annotate,
        "屏幕放大与标注"
    );
    assert_eq!(
        AppLanguage::ZhCn.resolve(None).strings().annotate_tool_text,
        "文本框"
    );
    for lang in AppLanguage::ALL {
        let s = lang.resolve(Some("en-US")).strings();
        for value in [
            s.hotkey_screen_annotate,
            s.annotate_tool_brush,
            s.annotate_tool_arrow,
            s.annotate_tool_rect,
            s.annotate_tool_mosaic,
            s.annotate_tool_text,
            s.annotate_color,
            s.annotate_color_red,
            s.annotate_color_orange,
            s.annotate_color_yellow,
            s.annotate_color_green,
            s.annotate_color_cyan,
            s.annotate_color_blue,
            s.annotate_color_purple,
            s.annotate_color_black,
            s.annotate_color_white,
            s.annotate_width,
            s.annotate_width_thin,
            s.annotate_width_medium,
            s.annotate_width_thick,
            s.annotate_undo,
            s.annotate_clear,
            s.annotate_copy,
            s.annotate_save,
            s.annotate_pin,
            s.annotate_exit,
            s.annotate_copied_toast,
        ] {
            assert!(!value.is_empty(), "empty annotate string for {lang:?}");
        }
    }
}
