use crate::{
    config::{AppConfig, DefaultWidgetMode},
    hotkey::{HotkeyAction, Modifiers},
    i18n::format_text,
    selection::DEFAULT_MIN_SELECTION_PX,
    widget::{Interaction, LiveSource, WidgetId, WidgetMode, WidgetState},
};

pub use super::state::AppController;

use super::{
    command::{RecordingTarget, SelectionPurpose},
    AppCommand, AppEvent, ExportRequest, ExportSource, ExportTarget, Interactive, Lifecycle,
    SelectionOutcome, SelectionRequest, ToastKind, TrayCommand, TrayMenuModel, WidgetPatch,
};

impl AppController {
    pub fn handle(&mut self, ev: AppEvent) -> Vec<AppCommand> {
        match ev {
            AppEvent::QuitRequested | AppEvent::Tray(TrayCommand::Quit) => self.quit(),
            AppEvent::Boot {
                autostart_launch: _,
            } if self.state.lifecycle == Lifecycle::Booting => self.boot(),
            AppEvent::Hotkey(action) => self.hotkey(action),
            AppEvent::Tray(command) => self.tray(command),
            AppEvent::SecondInstanceLaunched => self.tray(TrayCommand::OpenSettings),
            AppEvent::DisplaysChanged(desktop)
                if self.state.lifecycle != Lifecycle::ShuttingDown =>
            {
                self.displays_changed(desktop)
            }
            _ if self.state.lifecycle != Lifecycle::Running => Vec::new(),
            AppEvent::Selection(outcome) if self.state.interactive == Interactive::Selecting => {
                self.selection_completed(outcome)
            }
            AppEvent::ScreenAnnotate(outcome)
                if self.state.interactive == Interactive::ScreenAnnotating =>
            {
                self.screen_annotate_completed(outcome)
            }
            AppEvent::ScrollCapture(outcome)
                if self.state.interactive == Interactive::ScrollCapturing =>
            {
                self.scroll_capture_completed(outcome)
            }
            AppEvent::Widget { id, event } => self.widget_event(id, event),
            AppEvent::Web(event) => self.web_event(event),
            AppEvent::RecordingControl(action) => self.handle_recording_control(action),
            AppEvent::RecordingFinished(result) => self.handle_recording_finished(result),
            AppEvent::RecordingCancelled => self.handle_recording_cancelled(),
            AppEvent::ForegroundWindowChanged(window) => {
                self.handle_foreground_window_changed(window)
            }
            AppEvent::WindowMinimizeStarted(window) => self.handle_monitor_minimize_started(window),
            AppEvent::WindowMinimizePolled(window) => self.handle_monitor_minimize_polled(window),
            AppEvent::Stream { id, status } => self.stream_event(id, status),
            AppEvent::SettingsChanged(config) => self.settings_changed(*config),
            AppEvent::SetLanguage(language) => {
                if self.state.config.general.language == language {
                    return Vec::new();
                }
                let mut config = self.state.config.clone();
                config.general.language = language;
                self.settings_changed(config)
            }
            AppEvent::SetExcludeFromCapture(excluded) => {
                if self.state.config.general.exclude_from_capture == excluded {
                    return Vec::new();
                }
                let mut config = self.state.config.clone();
                config.general.exclude_from_capture = excluded;
                self.settings_changed(config)
            }
            AppEvent::SettingsClosed => {
                self.state.settings_open = false;
                Vec::new()
            }
            AppEvent::ExportFinished { request_id, result } => {
                self.handle_export_finished(request_id, result)
            }
            AppEvent::HotkeyRegistrationFailed {
                action,
                spec,
                reason,
            } => {
                if action == HotkeyAction::BeginSelection {
                    self.begin_hotkey_available = false;
                }
                let summary = format_text(self.strings().register_hotkey_failed, spec);
                vec![
                    AppCommand::Toast(ToastKind::Warn, format!("{summary}: {reason}")),
                    self.update_tray(),
                ]
            }
            _ => Vec::new(),
        }
    }

    fn boot(&mut self) -> Vec<AppCommand> {
        let mut commands = vec![AppCommand::RegisterHotkeys(
            self.state.config.hotkeys.clone(),
        )];
        self.state.lifecycle = Lifecycle::Running;
        let restored = self.restore_widgets();
        commands.push(self.update_tray());
        commands.extend(restored);
        if std::mem::take(&mut self.config_needs_persist) {
            commands.push(self.persist_config());
        }
        commands
    }

    fn hotkey(&mut self, action: HotkeyAction) -> Vec<AppCommand> {
        if self.state.lifecycle != Lifecycle::Running {
            return Vec::new();
        }
        let mut commands = Vec::new();
        match (action, self.state.interactive) {
            (HotkeyAction::BeginScreenAnnotate, _) => {
                commands.extend(self.handle_screen_annotate_hotkey());
            }
            (HotkeyAction::BeginSelection, _) if self.web_picker_busy() => {
                commands.extend(self.web_hotkey(action))
            }
            (HotkeyAction::BeginWebSelection | HotkeyAction::ToggleWebInteractive, _) => {
                commands.extend(self.web_hotkey(action))
            }
            (HotkeyAction::BeginSelection, Interactive::Selecting) => {
                self.state.interactive = Interactive::Idle;
                commands.push(AppCommand::CancelSelection);
            }
            (HotkeyAction::BeginSelection, Interactive::ScreenAnnotating) => {
                self.state.interactive = Interactive::Idle;
                commands.push(AppCommand::CancelScreenAnnotate);
            }
            (HotkeyAction::BeginSelection, Interactive::ScrollCapturing) => {
                self.state.interactive = Interactive::Idle;
                commands.push(AppCommand::CancelScrollCapture);
            }
            (HotkeyAction::BeginSelection, Interactive::Idle) => {
                self.state.interactive = Interactive::Selecting;
                self.selection_purpose = SelectionPurpose::Capture;
                commands.push(AppCommand::BeginSelection(SelectionRequest {
                    desktop: self.state.desktop.clone(),
                    frozen: Vec::new(),
                    windows: Vec::new(),
                    accent: self.selection_accent(),
                    min_selection_px: DEFAULT_MIN_SELECTION_PX,
                    purpose: SelectionPurpose::Capture,
                }));
            }
            (HotkeyAction::ToggleClickThroughAll, Interactive::Idle) => {
                let any_normal = self
                    .state
                    .widgets
                    .iter()
                    .any(|widget| widget.interaction == Interaction::Normal);
                let interaction = if any_normal {
                    Interaction::ClickThrough
                } else {
                    Interaction::Normal
                };
                let ids = self.widget_ids_in_order();
                for id in ids {
                    if let Some(widget) = self.state.widgets.get_mut(id) {
                        widget.interaction = interaction;
                        commands.push(AppCommand::ApplyWidgetPatch {
                            id,
                            patch: WidgetPatch {
                                interaction: Some(interaction),
                                ..WidgetPatch::default()
                            },
                        });
                    }
                }
                if !self.state.widgets.is_empty() {
                    commands.push(self.persist_widgets());
                    self.append_settings_widgets(&mut commands);
                }
            }
            (HotkeyAction::ToggleVisibilityAll, Interactive::Idle) => {
                let visible = !self.state.widgets.iter().any(|widget| widget.visible);
                let ids = self.widget_ids_in_order();
                for id in ids {
                    if let Some(widget) = self.state.widgets.get_mut(id) {
                        widget.visible = visible;
                        commands.push(AppCommand::ApplyWidgetPatch {
                            id,
                            patch: WidgetPatch {
                                visible: Some(visible),
                                ..WidgetPatch::default()
                            },
                        });
                    }
                }
                commands.push(self.update_tray());
                if !self.state.widgets.is_empty() {
                    commands.push(self.persist_widgets());
                    self.append_settings_widgets(&mut commands);
                }
            }
            (HotkeyAction::ToggleClickThroughAll | HotkeyAction::ToggleVisibilityAll, _) => {}
        }
        self.web_after_hotkey(action, &mut commands);
        commands
    }

    fn tray(&mut self, command: TrayCommand) -> Vec<AppCommand> {
        match command {
            TrayCommand::PinRegion => self.hotkey(HotkeyAction::BeginSelection),
            TrayCommand::PinWebRegion => self.hotkey(HotkeyAction::BeginWebSelection),
            TrayCommand::ToggleAllClickThrough => self.hotkey(HotkeyAction::ToggleClickThroughAll),
            TrayCommand::ToggleAllVisible => self.hotkey(HotkeyAction::ToggleVisibilityAll),
            TrayCommand::Quit => self.quit(),
            other => {
                if self.state.lifecycle != Lifecycle::Running {
                    return Vec::new();
                }
                let mut commands = Vec::new();
                commands.extend(match other {
                    TrayCommand::OpenSettings | TrayCommand::About => self.web_open_settings(),
                    TrayCommand::ToggleAutostart => {
                        let mut config = self.state.config.clone();
                        config.general.autostart = !config.general.autostart;
                        self.settings_changed(config)
                    }
                    TrayCommand::ShowWidget(id) => {
                        if let Some(load) = self.web_load_dormant(id) {
                            commands.extend(load);
                            return commands;
                        }
                        let Some(widget) = self.state.widgets.get_mut(id) else {
                            return commands;
                        };
                        widget.visible = !widget.visible;
                        let mut update = vec![AppCommand::ApplyWidgetPatch {
                            id,
                            patch: WidgetPatch {
                                visible: Some(widget.visible),
                                ..WidgetPatch::default()
                            },
                        }];
                        self.web_after_visibility(id, &mut update);
                        self.append_widget_list_changes(&mut update);
                        update
                    }
                    TrayCommand::CloseWidget(id) => self.close_widgets([id]),
                    TrayCommand::ToggleWebInteractive(id) => self.web_tray_toggle(id),
                    TrayCommand::CloseAllWidgets => self.close_widgets(self.widget_ids_in_order()),
                    TrayCommand::RecordRegion => self.begin_region_recording_selection(),
                    TrayCommand::RecordFullScreen => {
                        self.start_recording(RecordingTarget::FullScreenAtCursor)
                    }
                    _ => Vec::new(),
                });
                commands
            }
        }
    }

    fn settings_changed(&mut self, config: AppConfig) -> Vec<AppCommand> {
        let config = config.validated();
        let hotkeys_changed = config.hotkeys != self.state.config.hotkeys;
        let autostart_changed = config.general.autostart != self.state.config.general.autostart;
        let language_changed = config.general.language != self.state.config.general.language;
        let exclude_from_capture = config.general.exclude_from_capture;
        let affinity_changed =
            exclude_from_capture != self.state.config.general.exclude_from_capture;
        let launcher_changed =
            config.general.widget_launcher_style != self.state.config.general.widget_launcher_style;
        let default_topmost_changed =
            config.general.default_always_on_top != self.state.config.general.default_always_on_top;
        let ocr_modifier_changed =
            config.general.ocr_hold_modifier != self.state.config.general.ocr_hold_modifier;
        let mut commands: Vec<_> = self.web_companion_change(&config).into_iter().collect();
        commands.extend(self.web_settings_changed(&config));
        self.state.config = config;
        if affinity_changed {
            commands.push(AppCommand::UpdateCaptureAffinity {
                exclude_from_capture,
            });
            commands.push(AppCommand::PersistConfigNow(Box::new(
                self.state.config.clone(),
            )));
        } else if launcher_changed || default_topmost_changed || ocr_modifier_changed {
            commands.push(AppCommand::PersistConfigNow(Box::new(
                self.state.config.clone(),
            )));
        } else {
            commands.push(self.persist_config());
        }
        if hotkeys_changed {
            self.begin_hotkey_available = true;
            commands.push(AppCommand::RegisterHotkeys(
                self.state.config.hotkeys.clone(),
            ));
        }
        if autostart_changed {
            commands.push(AppCommand::SetAutostart(
                self.state.config.general.autostart,
            ));
        }
        commands.push(self.update_tray());
        if language_changed {
            commands.push(AppCommand::UpdateSettingsWidgets(self.widget_snapshot()));
        }
        commands
    }

    fn selection_completed(&mut self, outcome: SelectionOutcome) -> Vec<AppCommand> {
        self.state.interactive = Interactive::Idle;
        let purpose = std::mem::take(&mut self.selection_purpose);
        let (monitor, rect, modifiers, window_hint) = match outcome {
            SelectionOutcome::Completed {
                monitor,
                rect,
                modifiers,
                window_hint,
            } => (monitor, rect, modifiers, window_hint),
            SelectionOutcome::StaticPin {
                monitor,
                rect,
                modifiers: _,
            } => return self.capture_screenshot_selection(monitor, rect),
            SelectionOutcome::RealtimeRegion {
                monitor: _,
                rect,
                window_hint: _,
            } => return self.pin_realtime_web_selection(rect, purpose),
            SelectionOutcome::RecordRegion { monitor, rect } => {
                return self.start_recording(RecordingTarget::Region { monitor, rect });
            }
            SelectionOutcome::RecordFullScreen { monitor } => {
                return self.start_recording(RecordingTarget::FullScreenMonitor(monitor));
            }
            SelectionOutcome::ScrollCapture { monitor, rect } => {
                return self.begin_scroll_capture(monitor, rect);
            }
            SelectionOutcome::Cancelled => return Vec::new(),
            SelectionOutcome::Failed(reason) => {
                return vec![AppCommand::Toast(
                    ToastKind::Error,
                    format_text(self.strings().capture_failed, reason),
                )];
            }
        };
        if rect.is_empty() {
            return Vec::new();
        }

        let save_file = modifiers.contains(Modifiers::SHIFT);
        let copy = modifiers.contains(Modifiers::CTRL);
        if save_file || copy {
            return self.export_commands(ExportSource::Selection(rect, monitor), save_file, copy);
        }
        if !self.pinning_enabled {
            return vec![AppCommand::Toast(
                ToastKind::Info,
                self.strings().legacy_pin_notice.into(),
            )];
        }

        let id = self.widget_ids.alloc();
        if id == WidgetId::EXHAUSTED {
            return vec![AppCommand::Toast(
                ToastKind::Error,
                self.strings().no_widget_ids.to_owned(),
            )];
        }
        let source = match window_hint {
            Some(hint)
                if self.capabilities.window_bound_capture
                    && self.state.config.capture.prefer_window_capture
                    && hint.frame.contains_rect(&rect) =>
            {
                LiveSource::Window {
                    window: hint.window,
                    crop: rect.to_local(hint.frame.origin()),
                    title_hint: hint.title,
                    fallback_region: rect,
                }
            }
            _ => LiveSource::ScreenRegion { monitor, rect },
        };
        let mode = if self.state.config.widget.default_mode == DefaultWidgetMode::Live {
            WidgetMode::Live(source)
        } else {
            self.remembered_sources.insert(id, source);
            WidgetMode::Snapshot
        };
        let widget = WidgetState::from_selection(
            id,
            rect,
            mode,
            &self.state.config.widget,
            self.now_unix_ms,
        );
        let mut commands = vec![AppCommand::CreateWidget {
            state: widget.clone(),
            initial_frame_from_selection: true,
        }];
        commands.extend(self.start_stream_for(&widget));
        self.state.widgets.insert(widget);
        self.append_widget_list_changes(&mut commands);
        commands
    }

    pub(super) fn export_commands(
        &mut self,
        source: ExportSource,
        file: bool,
        clipboard: bool,
    ) -> Vec<AppCommand> {
        let mut commands = Vec::new();
        let copy = clipboard || (file && self.state.config.export.also_copy_when_saving);
        if file {
            let export = &self.state.config.export;
            let target = ExportTarget::File {
                dir: export.save_dir.clone(),
                format: export.format,
                jpeg_quality: export.jpeg_quality,
            };
            if !copy {
                return vec![self.export_command(source, target)];
            }
            commands.push(self.export_command(source.clone(), target));
        }
        if copy {
            commands.push(self.export_command(source, ExportTarget::Clipboard));
        }
        commands
    }

    pub(super) fn export_command(
        &mut self,
        source: ExportSource,
        target: ExportTarget,
    ) -> AppCommand {
        let request_id = self.state.next_export_id;
        if request_id == 0 {
            return AppCommand::Toast(ToastKind::Error, self.strings().no_export_ids.to_owned());
        }
        self.state.next_export_id = request_id.checked_add(1).unwrap_or_default();
        AppCommand::Export(ExportRequest {
            request_id,
            source,
            target,
        })
    }

    fn quit(&mut self) -> Vec<AppCommand> {
        if self.state.lifecycle == Lifecycle::ShuttingDown {
            return Vec::new();
        }
        let mut commands = Vec::new();
        let web_shutdown = self.web_before_quit(&mut commands);
        self.state.lifecycle = Lifecycle::ShuttingDown;
        let annotating = self.state.interactive == Interactive::ScreenAnnotating;
        let scrolling = self.state.interactive == Interactive::ScrollCapturing;
        self.state.interactive = Interactive::Idle;
        self.state.settings_open = false;
        if std::mem::take(&mut self.recording_active) {
            commands.push(AppCommand::StopRecording);
        }
        if annotating {
            commands.push(AppCommand::CancelScreenAnnotate);
        }
        if scrolling {
            commands.push(AppCommand::CancelScrollCapture);
        }
        commands.extend([AppCommand::CancelSelection, AppCommand::CloseSettings]);
        if self.state.config.general.restore_widgets_on_start {
            commands.push(self.persist_widgets());
        }
        commands.extend(
            self.state
                .widgets
                .iter()
                .filter(|widget| widget.is_live() && widget.web_clip().is_none())
                .map(|widget| AppCommand::StopStream(widget.id)),
        );
        commands.extend(
            self.widget_ids_in_order()
                .into_iter()
                .map(AppCommand::DestroyWidget),
        );
        self.uncloak_all_monitors_for_quit(&mut commands);
        self.state.widgets = Default::default();
        self.remembered_sources.clear();
        self.restored_widgets.clear();
        commands.push(self.persist_config());
        self.web_finish_quit(web_shutdown, &mut commands);
        commands.push(AppCommand::Quit);
        commands
    }

    pub(super) fn widget_ids_in_order(&self) -> Vec<WidgetId> {
        self.state.widgets.iter().map(|widget| widget.id).collect()
    }

    fn widget_snapshot(&self) -> Vec<WidgetState> {
        self.state.widgets.iter().cloned().collect()
    }

    fn persist_config(&self) -> AppCommand {
        AppCommand::PersistConfig(Box::new(self.state.config.clone()))
    }

    pub(super) fn persist_widgets(&self) -> AppCommand {
        AppCommand::PersistWidgets(self.web_persisted_widgets())
    }

    fn update_tray(&self) -> AppCommand {
        let widgets = self
            .state
            .widgets
            .iter()
            .map(|widget| (widget.id, widget.title.clone(), widget.visible))
            .collect::<Vec<_>>();
        let all_visible = !widgets.is_empty() && widgets.iter().all(|widget| widget.2);
        AppCommand::UpdateTray(TrayMenuModel {
            begin_selection_hotkey_label: if self.begin_hotkey_available {
                self.state.config.hotkeys.begin_selection.to_string()
            } else {
                self.strings().hotkey_unavailable.to_owned()
            },
            widgets,
            autostart: self.state.config.general.autostart,
            all_visible,
            pin_web_region_hotkey_label: self.web_hotkey_label(),
        })
    }

    pub(super) fn append_widget_list_changes(&self, commands: &mut Vec<AppCommand>) {
        commands.extend([self.persist_widgets(), self.update_tray()]);
        self.append_settings_widgets(commands);
    }

    pub(super) fn append_settings_widgets(&self, commands: &mut Vec<AppCommand>) {
        if self.state.settings_open {
            commands.push(AppCommand::UpdateSettingsWidgets(self.widget_snapshot()));
        }
    }
}
