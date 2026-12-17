use std::path::PathBuf;

use super::*;

#[test]
fn t17_tray_opens_settings_and_records_it() {
    let mut controller = running(AppConfig::default());
    assert!(!controller.state().settings_open());
    assert!(
        matches!(controller.handle(AppEvent::Tray(TrayCommand::OpenSettings)).as_slice(), [
        AppCommand::OpenSettings { config, widgets }
    ] if **config == AppConfig::default() && widgets.is_empty())
    );
    assert!(controller.state().settings_open());
}

#[test]
fn t18_tray_requests_focus_for_settings_already_open() {
    let mut controller = running(AppConfig::default());
    controller.handle(AppEvent::Tray(TrayCommand::OpenSettings));
    assert!(matches!(
        controller
            .handle(AppEvent::Tray(TrayCommand::OpenSettings))
            .as_slice(),
        [AppCommand::OpenSettings { .. }]
    ));
    assert!(controller.state().settings_open());
}

#[test]
fn t19_settings_change_persists_and_only_reconfigures_changed_services() {
    let mut controller = running(AppConfig::default());
    let mut config = AppConfig::default();
    config.general.autostart = true;
    config.hotkeys.begin_selection = "Win+F12".parse().unwrap();
    let commands = controller.handle(AppEvent::SettingsChanged(Box::new(config.clone())));
    assert!(matches!(commands.as_slice(), [
        AppCommand::PersistConfig(saved), AppCommand::RegisterHotkeys(hotkeys),
        AppCommand::SetAutostart(true), AppCommand::UpdateTray(tray),
    ] if **saved == config && *hotkeys == config.hotkeys && tray.autostart));
    assert_eq!(controller.state().config(), &config);
    config.general.restore_widgets_on_start = true;
    assert!(matches!(
        controller
            .handle(AppEvent::SettingsChanged(Box::new(config)))
            .as_slice(),
        [AppCommand::PersistConfig(_), AppCommand::UpdateTray(_)]
    ));
}

#[test]
fn editing_web_hotkeys_persists_and_re_registers_both_bindings() {
    let mut controller = running(AppConfig::default());
    controller.set_capabilities(PlatformCapabilities {
        web_widgets: true,
        ..PlatformCapabilities::default()
    });
    let mut config = AppConfig::default();
    config.hotkeys.begin_web_selection = "Ctrl+Alt+Y".parse().unwrap();
    config.hotkeys.toggle_web_interactive = "Ctrl+Alt+U".parse().unwrap();
    let commands = controller.handle(AppEvent::SettingsChanged(Box::new(config.clone())));
    assert!(matches!(
        commands.as_slice(),
        [AppCommand::PersistConfig(saved), AppCommand::RegisterHotkeys(hotkeys), AppCommand::UpdateTray(tray)]
            if **saved == config && *hotkeys == config.hotkeys
                && tray.pin_web_region_hotkey_label.as_deref() == Some("Ctrl+Alt+Y")
    ));
}

#[test]
fn language_change_persists_refreshes_both_surfaces_and_localizes_subsequent_toasts() {
    use crate::i18n::{AppLanguage, ResolvedLanguage};

    let mut controller = running(AppConfig::default());
    controller.set_system_language(ResolvedLanguage::JaJp);
    controller.handle(AppEvent::Tray(TrayCommand::OpenSettings));
    for language in [AppLanguage::ZhCn, AppLanguage::System] {
        let commands = controller.handle(AppEvent::SetLanguage(language));
        assert!(matches!(
            commands.as_slice(),
            [
                AppCommand::PersistConfig(config),
                AppCommand::UpdateTray(_),
                AppCommand::UpdateSettingsWidgets(_),
            ] if config.general.language == language
        ));
        assert!(controller
            .handle(AppEvent::SetLanguage(language))
            .is_empty());
        let notices = controller.handle(AppEvent::ExportFinished {
            request_id: 1,
            result: Ok(ExportOutcome::File(PathBuf::from("Pinlet.png"))),
        });
        let text = match language {
            AppLanguage::ZhCn => "已保存到 Pinlet.png",
            AppLanguage::System => "Pinlet.png に保存しました",
            _ => unreachable!(),
        };
        assert!(
            matches!(notices.as_slice(), [AppCommand::Toast(ToastKind::Info, message)] if message == text)
        );
    }
}

#[test]
fn changing_capture_exclusion_updates_windows_and_persists_without_debounce() {
    let mut controller = running(AppConfig::default());
    assert!(controller
        .handle(AppEvent::SetExcludeFromCapture(true))
        .is_empty());

    for exclude in [false, true] {
        let commands = controller.handle(AppEvent::SetExcludeFromCapture(exclude));
        assert!(matches!(
            commands.as_slice(),
            [
                AppCommand::UpdateCaptureAffinity { exclude_from_capture },
                AppCommand::PersistConfigNow(config),
                AppCommand::UpdateTray(_),
            ] if *exclude_from_capture == exclude
                && config.general.exclude_from_capture == exclude
        ));
        assert_eq!(
            controller.state().config().general.exclude_from_capture,
            exclude
        );
    }
}

#[test]
fn t20_settings_closed_clears_the_open_flag() {
    let mut controller = running(AppConfig::default());
    controller.handle(AppEvent::Tray(TrayCommand::OpenSettings));
    assert!(controller.handle(AppEvent::SettingsClosed).is_empty());
    assert!(!controller.state().settings_open());
}

#[test]
fn t24_file_export_success_toasts_the_saved_path() {
    let mut controller = running(AppConfig::default());
    assert!(matches!(controller.handle(AppEvent::ExportFinished {
        request_id: 1,
        result: Ok(ExportOutcome::File(PathBuf::from("Pinlet.png"))),
    }).as_slice(), [AppCommand::Toast(ToastKind::Info, text)] if text == "Saved to Pinlet.png"));
}

#[test]
fn t25_export_failure_toasts_the_reason() {
    let mut controller = running(AppConfig::default());
    assert!(matches!(controller.handle(AppEvent::ExportFinished {
        request_id: 1, result: Err("disk full".to_owned())
    }).as_slice(), [AppCommand::Toast(ToastKind::Error, text)] if text == "disk full"));
}

#[test]
fn t26_second_instance_opens_settings() {
    let mut controller = running(AppConfig::default());
    assert!(matches!(
        controller
            .handle(AppEvent::SecondInstanceLaunched)
            .as_slice(),
        [AppCommand::OpenSettings { .. }]
    ));
    assert!(controller.state().settings_open());
}

#[test]
fn t27_quit_persists_before_stopping_and_destroys_before_exit() {
    let mut controller = with_widgets(
        AppConfig::default(),
        vec![widget(1, true), widget(2, false)],
    );
    controller.handle(AppEvent::Tray(TrayCommand::OpenSettings));
    controller.handle(begin());
    let commands = controller.handle(AppEvent::Tray(TrayCommand::Quit));
    assert!(matches!(commands.as_slice(), [
        AppCommand::CancelSelection, AppCommand::CloseSettings, AppCommand::PersistWidgets(saved),
        AppCommand::StopStream(WidgetId(1)), AppCommand::DestroyWidget(WidgetId(1)),
        AppCommand::DestroyWidget(WidgetId(2)), AppCommand::PersistConfig(_), AppCommand::Quit
    ] if saved.len() == 2));
    assert_eq!(controller.state().lifecycle(), Lifecycle::ShuttingDown);
    assert_eq!(controller.state().interactive(), Interactive::Idle);
    assert!(!controller.state().settings_open());
    assert!(controller.state().widgets().is_empty());
    assert!(controller.handle(AppEvent::QuitRequested).is_empty());
    assert!(controller
        .handle(AppEvent::SecondInstanceLaunched)
        .is_empty());
}

#[test]
fn t28_displays_changed_cancels_active_selection_before_other_effects() {
    let mut controller = running(AppConfig::default());
    controller.handle(begin());
    let changed = VirtualDesktop {
        monitors: vec![monitor(1, PRIMARY)],
    };
    assert!(
        matches!(controller.handle(AppEvent::DisplaysChanged(changed.clone())).as_slice(), [
        AppCommand::CancelSelection, AppCommand::PersistWidgets(saved),
    ] if saved.is_empty())
    );
    assert_eq!(controller.state().interactive(), Interactive::Idle);
    assert_eq!(controller.state().desktop(), &changed);
}

#[test]
fn t29_failed_selection_hotkey_registration_updates_the_tray_and_warns() {
    let mut controller = running(AppConfig::default());
    let spec = controller.state().config().hotkeys.begin_selection;
    assert!(
        matches!(controller.handle(AppEvent::HotkeyRegistrationFailed {
        action: HotkeyAction::BeginSelection, spec, reason: HotkeyError::Conflict,
    }).as_slice(), [AppCommand::Toast(ToastKind::Warn, message), AppCommand::UpdateTray(tray)]
        if message.contains("Ctrl+Alt+P") && message.contains("already in use")
            && tray.begin_selection_hotkey_label == "hotkey unavailable")
    );
}

#[test]
fn quitting_while_booting_is_safe() {
    let mut controller = AppController::new(AppConfig::default(), desktop());
    assert!(matches!(
        controller.handle(AppEvent::QuitRequested).as_slice(),
        [
            AppCommand::CancelSelection,
            AppCommand::CloseSettings,
            AppCommand::PersistConfig(_),
            AppCommand::Quit
        ]
    ));
    assert!(controller.handle(boot()).is_empty());
}
