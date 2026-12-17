use std::{
    fs,
    ops::ControlFlow,
    path::Path,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use pinlet_core::{
    config::{AppConfig, ConfigStore},
    controller::{
        AppCommand, AppController, AppEvent, AppState, Lifecycle, TrayCommand, WebCommand, WebEvent,
    },
    geometry::VirtualDesktop,
    hotkey::HotkeyAction,
    i18n::{AppLanguage, NoticeText, INSTALL_LANG_FILE},
    widget::{LiveSource, WidgetMode},
};
use pinlet_platform_windows::{
    capture::selftest_wgc_calibration,
    paths,
    runtime::{ShellEvent, WindowsShell},
    system::{capture_affinity, locale, motion, os_version},
};

use crate::{
    cli::Options,
    executor::Executor,
    logging,
    persist::{Persistence, StartupWidgets},
    web_executor::{discover_runtime, dormant},
};

pub(crate) fn run(options: Options) -> Result<i32, String> {
    if options.selftest_wgc_calibration {
        selftest_wgc_calibration()?;
        return Ok(0);
    }
    if options.quit {
        WindowsShell::request_quit()?;
        return Ok(0);
    }
    let build = os_version::require_supported_windows()?;
    let Some(mut shell) = WindowsShell::start()? else {
        return Ok(0);
    };
    let paths = paths::resolve()?;
    let measurement = std::env::var_os("PINLET_WEB_MEASURE").is_some_and(|value| value == "1")
        && paths.exe_path.with_file_name("pinlet.portable").is_file();
    let mut debug_web = options.debug_web.clone();
    let probe = debug_web
        .as_ref()
        .filter(|debug| matches!(debug.clip.url.host(), "127.0.0.1" | "localhost") && measurement)
        .cloned();
    if probe.is_some() {
        debug_web = None;
    }
    let logs = logging::initialize(
        &paths.log_dir,
        options.log_level,
        shell.panic_tray_cleanup(),
    )?;
    tracing::info!(
        build,
        autostart_launch = options.autostart,
        "Pinlet startup"
    );

    let config_path = paths.config_dir.join("config.toml");
    let initial_language = (!config_path.exists())
        .then(|| read_install_language_seed(&paths.exe_path))
        .flatten();
    let store = ConfigStore::new(config_path);
    let (mut config, store, mut repair, startup_notice) = match store
        .load_with_initial_language(initial_language)
    {
        Ok((config, warning)) => {
            let notice = warning.as_ref().map(|warning| {
                tracing::warn!(%warning, "Configuration loaded with a repair");
                NoticeText::ConfigRepaired
            });
            (config, Some(store), warning.is_some(), notice)
        }
        Err(error) => {
            tracing::warn!(%error, "Could not load configuration. Using defaults for this session");
            let mut defaults = AppConfig::default();
            if let Some(language) = initial_language {
                defaults.general.language = language;
            }
            (defaults, None, false, Some(NoticeText::ConfigLoadFailed))
        }
    };
    let system_language = locale::initialize(config.general.language);
    if let Err(error) = capture_affinity::set_excluded(config.general.exclude_from_capture) {
        tracing::warn!(%error, "Could not initialize capture visibility");
    }
    let startup_notice = startup_notice.map(|notice| notice.text(locale::strings()).to_owned());
    let (mut platform, autostart) =
        shell.platform_with_capture(paths, build, config.capture.backend);
    platform.web.configure(&config.web);
    match autostart {
        Ok(enabled) if enabled != config.general.autostart => {
            config.general.autostart = enabled;
            repair = true;
        }
        Ok(_) => {}
        Err(error) => tracing::warn!(%error, "Could not read launch-at-login status"),
    }
    let persistence = Persistence::new(store, &platform.paths, shell.ui_waker());
    let mut startup =
        Some(persistence.read_startup(&logs.0, config.general.restore_widgets_on_start));
    let sink = shell.event_sink();
    let mut executor = Executor::new(
        persistence,
        config.general.autostart,
        startup_notice,
        sink.clone(),
        shell.widget_overlay(),
        shell.ui_waker(),
        &logs,
    );
    log_displays(&platform.desktop);
    let mut controller = AppController::new(config, platform.desktop.clone());
    controller.set_capabilities(platform.capabilities.clone());
    controller.set_system_language(system_language);
    let request_window_capture = shell.window_capture_probe(build);
    if repair {
        controller.mark_config_repaired();
    }
    let system_motion = motion::animations_enabled()
        .inspect_err(
            |error| tracing::warn!(%error, "Could not read the system animation preference"),
        )
        .ok();
    shell.set_ui_preferences(system_motion);

    let sync_settings_autostart = shell.settings_autostart_sync();
    let boot_instant = Instant::now();
    let mut second_launch_waiting = false;
    let result = shell.run(&mut platform, |event, platform| {
        controller.set_now_monotonic_ms(monotonic_ms(boot_instant));
        let (commands, crop) = match event {
            ShellEvent::WindowCaptureAccess(result) => {
                match result {
                    Ok(()) => tracing::info!("Borderless window capture available"),
                    Err(reason) => tracing::info!(%reason, "Using screen-region capture"),
                }
                controller.set_capabilities(platform.capabilities.clone());
                controller.set_window_capture_pending(false);
                executor.complete_window_capture_probe(platform);
                return ControlFlow::Continue(None);
            }
            ShellEvent::Tick => {
                if executor.web.quitting {
                    return executor.finish_shutdown(platform);
                }
                if let Some(loaded) = take_startup_widgets(&mut startup) {
                    if let Some(id) = loaded.id_seed {
                        controller.seed_widget_ids_after(id);
                    }
                    let widgets = executor.prepare_startup(loaded, &platform.desktop);
                    executor
                        .web
                        .startup(&widgets, controller.state().config(), platform);
                    controller.set_capabilities(platform.capabilities.clone());
                    if widgets.iter().any(|widget| {
                        matches!(widget.mode, WidgetMode::Live(LiveSource::Window { .. }))
                    }) && request_window_capture()
                    {
                        controller.set_window_capture_pending(true);
                        executor.defer_window_capture();
                    } else {
                        // Warm up borderless WGC permission in the background so Path C
                        // local window monitoring works immediately on first `Ctrl+Alt+W`.
                        let _ = request_window_capture();
                    }
                    controller.set_restored_widgets(widgets);
                    sink.send(AppEvent::Boot {
                        autostart_launch: options.autostart,
                    });
                    if second_launch_waiting {
                        sink.send(AppEvent::SecondInstanceLaunched);
                    }
                }
                while let Some(event) = executor.next_stream_event() {
                    let commands = controller.handle(event);
                    executor.run(commands, controller.state().config(), platform, None)?;
                }
                let (minimized_windows, monitor_deadline) =
                    executor.poll_monitored_minimized(Instant::now());
                for window in minimized_windows {
                    let commands = controller.handle(AppEvent::WindowMinimizePolled(window));
                    executor.run(commands, controller.state().config(), platform, None)?;
                }
                executor.sync_monitors(&controller.state().active_monitor_windows());
                if controller.state().lifecycle() == Lifecycle::Running {
                    if let Some(debug) = debug_web.take() {
                        if controller.state().config().web.enabled {
                            discover_runtime(platform);
                            controller.set_capabilities(platform.capabilities.clone());
                        }
                        let frame = debug.frame(&platform.desktop, 0);
                        let commands = controller.create_debug_web_clip(debug.clip, frame);
                        sync_web_menu(controller.state(), platform);
                        executor.run(commands, controller.state().config(), platform, None)?;
                    }
                }
                let tick_deadline = executor.tick(platform);
                return ControlFlow::Continue(
                    tick_deadline.into_iter().chain(monitor_deadline).min(),
                );
            }
            ShellEvent::Warning(message) => {
                tracing::warn!("{message}");
                return ControlFlow::Continue(None);
            }
            ShellEvent::App(AppEvent::SecondInstanceLaunched) if startup.is_some() => {
                second_launch_waiting = true;
                return ControlFlow::Continue(None);
            }
            ShellEvent::App(event) => {
                executor.web.observe_event(&event);
                let web_intake = matches!(
                    event,
                    AppEvent::Tray(TrayCommand::PinWebRegion)
                        | AppEvent::Hotkey(HotkeyAction::BeginWebSelection)
                );
                if matches!(event, AppEvent::Web(WebEvent::ProbeRuntime))
                    || ((web_intake
                        || matches!(event, AppEvent::Tray(TrayCommand::ShowWidget(id))
                    if controller.state().widgets().get(id).is_some_and(dormant)))
                        && controller.state().config().web.enabled)
                {
                    discover_runtime(platform);
                    controller.set_capabilities(platform.capabilities.clone());
                }
                if matches!(
                    event,
                    AppEvent::ScreenAnnotate(_) | AppEvent::ScrollCapture(_)
                ) {
                    controller.set_now_unix_ms(now_unix_ms());
                }
                if let AppEvent::DisplaysChanged(desktop) = &event {
                    log_displays(desktop);
                }
                let update_autostart = matches!(
                    event,
                    AppEvent::SettingsChanged(_) | AppEvent::Tray(TrayCommand::ToggleAutostart)
                );
                let commands = controller.handle(event);
                if update_autostart {
                    sync_settings_autostart(controller.state().config().general.autostart);
                }
                (commands, None)
            }
            ShellEvent::WebProbeOpen(count) => {
                let Some(debug) = &probe else {
                    return ControlFlow::Continue(None);
                };
                if controller.state().config().web.enabled {
                    discover_runtime(platform);
                    controller.set_capabilities(platform.capabilities.clone());
                }
                if count == 0 {
                    let commands =
                        controller.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
                    let commands = if commands.iter().any(|command| {
                        matches!(command, AppCommand::Web(WebCommand::ReadClipboardForPicker))
                    }) {
                        controller.handle(AppEvent::Web(WebEvent::ClipboardText(Some(
                            debug.clip.url.as_str().to_owned(),
                        ))))
                    } else {
                        commands
                    };
                    return executor.run(commands, controller.state().config(), platform, None);
                }
                let mut commands = Vec::new();
                for index in 0..count {
                    let frame = debug.frame(&platform.desktop, index);
                    commands.extend(controller.create_debug_web_clip(debug.clip.clone(), frame));
                }
                (commands, None)
            }
            ShellEvent::WebProbeCompanion(enabled) => {
                if !measurement {
                    return ControlFlow::Continue(None);
                }
                let mut config = controller.state().config().clone();
                config.web.companion.enabled = enabled;
                (
                    controller.handle(AppEvent::SettingsChanged(Box::new(config))),
                    None,
                )
            }
            ShellEvent::RestartCapture => {
                tracing::debug!("Restarting live capture after a power or session notification");
                (controller.restart_live_streams(), None)
            }
            ShellEvent::GraphicsRebuilt => {
                let state = controller.state();
                executor.restore_graphics(
                    state
                        .widgets()
                        .iter()
                        .filter(|widget| {
                            !widget.is_live() || state.config().general.restore_widgets_on_start
                        })
                        .map(|widget| widget.id),
                    platform,
                );
                return ControlFlow::Continue(None);
            }
            ShellEvent::SelectionFinished { outcome, crop } => {
                if crop.is_some() {
                    controller.set_now_unix_ms(now_unix_ms());
                }
                (controller.handle(AppEvent::Selection(outcome)), crop)
            }
            ShellEvent::ToggleSettings if platform.ui.is_settings_open() => {
                (vec![AppCommand::CloseSettings], None)
            }
            ShellEvent::ToggleSettings => (
                controller.handle(AppEvent::Tray(TrayCommand::OpenSettings)),
                None,
            ),
        };
        if commands.iter().any(|command| {
            matches!(
                command,
                AppCommand::UpdateTray(_) | AppCommand::Web(WebCommand::SetInputMode { .. })
            )
        }) {
            sync_web_menu(controller.state(), platform);
        }
        if commands.iter().any(|cmd| {
            matches!(
                cmd,
                AppCommand::BeginSelection(req)
                    if controller.state().config().capture.prefer_window_capture
                        || matches!(
                            req.purpose,
                            pinlet_core::controller::SelectionPurpose::WindowMonitor(_)
                        )
            )
        }) {
            request_window_capture();
        }
        let deadline = executor.run(commands, controller.state().config(), platform, crop)?;
        if let Some(outcome) = executor.take_selection_failure() {
            let commands = controller.handle(AppEvent::Selection(outcome));
            executor.run(commands, controller.state().config(), platform, None)?;
        }
        if let Some(outcome) = executor.take_screen_annotate_failure() {
            let commands = controller.handle(AppEvent::ScreenAnnotate(outcome));
            executor.run(commands, controller.state().config(), platform, None)?;
        }
        if let Some(outcome) = executor.take_scroll_capture_failure() {
            let commands = controller.handle(AppEvent::ScrollCapture(outcome));
            executor.run(commands, controller.state().config(), platform, None)?;
        }
        for (id, error) in executor.take_widget_creation_failures() {
            let commands = controller.widget_creation_failed(id, &error);
            executor.run(commands, controller.state().config(), platform, None)?;
        }
        executor.sync_monitors(&controller.state().active_monitor_windows());
        ControlFlow::Continue(deadline)
    });
    executor.flush(&mut platform);
    if let Err(error) = &result {
        tracing::error!(%error, "Windows message loop failed");
    }
    result
}

fn now_unix_ms() -> u64 {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}

fn monotonic_ms(origin: Instant) -> u64 {
    u64::try_from(origin.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn sync_web_menu(state: &AppState, platform: &mut pinlet_platform::Platform) {
    platform.tray.set_web_modes(
        state
            .widgets()
            .iter()
            .filter(|widget| widget.web_clip().is_some())
            .map(|widget| widget.id)
            .collect(),
        state.web.interactive,
    );
    platform.tray.set_dormant_web_widgets(
        state
            .widgets()
            .iter()
            .filter(|widget| dormant(widget))
            .map(|widget| widget.id)
            .collect(),
    );
}

fn take_startup_widgets(startup: &mut Option<Receiver<StartupWidgets>>) -> Option<StartupWidgets> {
    let loaded = match startup.as_ref()?.try_recv() {
        Ok(loaded) => loaded,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => {
            tracing::warn!("The initial widget state read did not complete");
            StartupWidgets::default()
        }
    };
    *startup = None;
    Some(loaded)
}

fn log_displays(desktop: &VirtualDesktop) {
    for monitor in &desktop.monitors {
        let rect = monitor.bounds;
        tracing::info!(
            display = %monitor.name, x = rect.x, y = rect.y,
            width = rect.w, height = rect.h, dpi = monitor.dpi,
            refresh_hz = monitor.refresh_hz, primary = monitor.is_primary,
            "Display"
        );
    }
}

fn read_install_language_seed(exe_path: &Path) -> Option<AppLanguage> {
    let seed_path = exe_path.with_file_name(INSTALL_LANG_FILE);
    let raw = fs::read_to_string(&seed_path).ok()?;
    AppLanguage::from_installer_lang(&raw)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            loop {
                let id = NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir()
                    .join(format!("pinlet-install-lang-{}-{id}", std::process::id()));
                if fs::create_dir(&path).is_ok() {
                    return Self(path);
                }
            }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reads_install_lang_seed_next_to_executable() {
        let dir = TempDir::new();
        let exe = dir.0.join("pinlet.exe");
        assert_eq!(read_install_language_seed(&exe), None);

        fs::write(dir.0.join(INSTALL_LANG_FILE), "chinesesimp\r\n").unwrap();
        assert_eq!(read_install_language_seed(&exe), Some(AppLanguage::ZhCn));

        fs::write(dir.0.join(INSTALL_LANG_FILE), "\u{feff}japanese\n").unwrap();
        assert_eq!(read_install_language_seed(&exe), Some(AppLanguage::JaJp));

        fs::write(dir.0.join(INSTALL_LANG_FILE), "unrecognized").unwrap();
        assert_eq!(read_install_language_seed(&exe), None);
    }
}
