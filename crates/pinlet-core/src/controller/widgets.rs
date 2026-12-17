use crate::{
    geometry::{saturating_position, ScreenRect},
    widget::{scaled_frame, Interaction, Opacity, SourceHealth, WidgetId, WidgetMode, WidgetState},
};

use super::{
    streams::replace_live_source, AppCommand, AppController, ExportSource, Lifecycle, ToastKind,
    WidgetAction, WidgetEvent, WidgetPatch,
};

const WHEEL_SCALE_STEP: f32 = 0.10;

impl AppController {
    pub(super) fn widget_event(&mut self, id: WidgetId, event: WidgetEvent) -> Vec<AppCommand> {
        match event {
            WidgetEvent::ContextAction(action) => {
                let previous = self.web_frame(id);
                let mut commands = self.widget_web_or_capture_action(id, action);
                self.web_after_widget_event(id, event, previous, &mut commands);
                return commands;
            }
            WidgetEvent::CloseRequested => return self.close_widgets([id]),
            WidgetEvent::Moved(_)
            | WidgetEvent::Resized(_)
            | WidgetEvent::OpacityWheel { .. }
            | WidgetEvent::ScaleWheel { .. } => {}
        }
        let previous = self.web_frame(id);
        let Some(widget) = self.state.widgets.get_mut(id) else {
            return Vec::new();
        };
        let mut commands = match event {
            WidgetEvent::OpacityWheel { notches } => {
                widget.opacity = widget
                    .opacity
                    .stepped(notches, self.state.config.widget.wheel_opacity_step);
                vec![
                    patch(
                        id,
                        WidgetPatch {
                            opacity: Some(widget.opacity),
                            ..WidgetPatch::default()
                        },
                    ),
                    self.persist_widgets(),
                ]
            }
            WidgetEvent::ScaleWheel { notches } if widget.interaction != Interaction::Locked => {
                let frame =
                    scaled_frame(widget.frame, widget.source_size, notches, WHEEL_SCALE_STEP);
                if frame == widget.frame {
                    return Vec::new();
                }
                widget.frame = frame;
                widget.recompute_scale();
                vec![
                    patch(
                        id,
                        WidgetPatch {
                            frame: Some(frame),
                            ..WidgetPatch::default()
                        },
                    ),
                    self.persist_widgets(),
                ]
            }
            WidgetEvent::Moved(frame) | WidgetEvent::Resized(frame) => {
                widget.frame = frame;
                widget.recompute_scale();
                vec![self.persist_widgets()]
            }
            WidgetEvent::ScaleWheel { .. }
            | WidgetEvent::CloseRequested
            | WidgetEvent::ContextAction(_) => Vec::new(),
        };
        self.web_after_widget_event(id, event, previous, &mut commands);
        commands
    }

    fn widget_web_or_capture_action(
        &mut self,
        id: WidgetId,
        action: WidgetAction,
    ) -> Vec<AppCommand> {
        self.web_widget_action(id, action)
            .unwrap_or_else(|| self.widget_action(id, action))
    }

    fn widget_action(&mut self, id: WidgetId, action: WidgetAction) -> Vec<AppCommand> {
        let Some(mut widget) = self.state.widgets.get(id).cloned() else {
            return Vec::new();
        };
        let changes = match action {
            WidgetAction::ToggleMode => return self.toggle_widget_mode(widget),
            WidgetAction::TogglePause => return self.toggle_pause(widget),
            WidgetAction::RefreshNow if widget.is_live() => {
                return vec![AppCommand::RefreshWidgetNow(id)];
            }
            WidgetAction::RefreshNow => return Vec::new(),
            WidgetAction::ToggleSourceCloak => return self.toggle_monitor_source_cloak(id),
            WidgetAction::Web(_) => return Vec::new(),
            WidgetAction::CopyToClipboard => {
                return self.export_commands(ExportSource::Widget(id), false, true);
            }
            WidgetAction::SaveToFile => {
                return self.export_commands(ExportSource::Widget(id), true, false);
            }
            WidgetAction::Close => return self.close_widgets([id]),
            WidgetAction::ToggleAlwaysOnTop => {
                widget.always_on_top = !widget.always_on_top;
                if let Some(monitor) = self.state.monitors.get_mut(&id) {
                    monitor.always_on_top = widget.always_on_top;
                }
                WidgetPatch {
                    always_on_top: Some(widget.always_on_top),
                    ..WidgetPatch::default()
                }
            }
            WidgetAction::SetOpacityPercent(percent) => {
                widget.opacity = Opacity::new(f32::from(percent) / 100.0);
                WidgetPatch {
                    opacity: Some(widget.opacity),
                    ..WidgetPatch::default()
                }
            }
            WidgetAction::SetInteraction(interaction) => {
                widget.interaction = interaction;
                WidgetPatch {
                    interaction: Some(interaction),
                    ..WidgetPatch::default()
                }
            }
            WidgetAction::ResetScale => {
                if widget.interaction == Interaction::Locked || widget.source_size.is_empty() {
                    return Vec::new();
                }
                let old = widget.frame;
                let new = widget.source_size;
                widget.frame = ScreenRect::new(
                    saturating_position(
                        i64::from(old.x) + i64::from(old.w / 2) - i64::from(new.w / 2),
                    ),
                    saturating_position(
                        i64::from(old.y) + i64::from(old.h / 2) - i64::from(new.h / 2),
                    ),
                    new.w,
                    new.h,
                );
                widget.recompute_scale();
                WidgetPatch {
                    frame: Some(widget.frame),
                    ..WidgetPatch::default()
                }
            }
        };
        self.state.widgets.insert(widget);
        let mut commands = vec![patch(id, changes), self.persist_widgets()];
        self.append_settings_widgets(&mut commands);
        commands
    }

    fn toggle_pause(&mut self, mut widget: WidgetState) -> Vec<AppCommand> {
        if !widget.is_live() {
            return Vec::new();
        }
        let paused = match widget.health {
            SourceHealth::Ok => true,
            SourceHealth::PausedByUser => false,
            _ => return Vec::new(),
        };
        let id = widget.id;
        widget.health = if paused {
            SourceHealth::PausedByUser
        } else {
            SourceHealth::Ok
        };
        let changes = WidgetPatch {
            health: Some(widget.health.clone()),
            ..WidgetPatch::default()
        };
        self.state.widgets.insert(widget);
        let mut commands = vec![
            AppCommand::UpdateStream {
                id,
                max_fps: None,
                paused: Some(paused),
            },
            patch(id, changes),
        ];
        self.append_settings_widgets(&mut commands);
        commands
    }

    fn toggle_widget_mode(&mut self, mut widget: WidgetState) -> Vec<AppCommand> {
        let id = widget.id;
        let mut commands = match &widget.mode {
            WidgetMode::Live(source) => {
                self.remembered_sources.insert(id, source.clone());
                widget.mode = WidgetMode::Snapshot;
                widget.health = SourceHealth::Ok;
                vec![
                    AppCommand::StopStream(id),
                    patch(
                        id,
                        WidgetPatch {
                            health: Some(SourceHealth::Ok),
                            mode_snapshot_freeze: true,
                            ..WidgetPatch::default()
                        },
                    ),
                ]
            }
            WidgetMode::Snapshot => {
                let source = match self.remembered_sources.get(&id) {
                    Some(source) => self.available_source(source),
                    None => self.screen_source(
                        ScreenRect::new(
                            widget.frame.x,
                            widget.frame.y,
                            widget.source_size.w,
                            widget.source_size.h,
                        ),
                        None,
                    ),
                };
                let Some(source) = source else {
                    return vec![AppCommand::Toast(
                        ToastKind::Warn,
                        self.strings().no_capture_display.to_owned(),
                    )];
                };
                self.remembered_sources.remove(&id);
                widget.health = SourceHealth::Ok;
                replace_live_source(&mut widget, source);
                self.start_stream_for(&widget).into_iter().collect()
            }
        };
        self.state.widgets.insert(widget);
        commands.push(self.persist_widgets());
        self.append_settings_widgets(&mut commands);
        commands
    }

    pub(super) fn close_widgets(
        &mut self,
        ids: impl IntoIterator<Item = WidgetId>,
    ) -> Vec<AppCommand> {
        let mut commands = Vec::new();
        for id in ids {
            if self.web_frame(id).is_some() {
                self.web_before_close(id, &mut commands);
            }
            self.uncloak_before_monitor_close(id, &mut commands);
            if let Some(widget) = self.remove_widget(id) {
                if widget.is_live() && widget.web_clip().is_none() {
                    commands.push(AppCommand::StopStream(id));
                }
                commands.push(AppCommand::DestroyWidget(id));
            }
        }
        if !commands.is_empty() {
            self.append_widget_list_changes(&mut commands);
        }
        commands
    }

    /// Rolls back optimistic widget creation when the executor could not create its window.
    pub fn widget_creation_failed(&mut self, id: WidgetId, reason: &str) -> Vec<AppCommand> {
        if self.state.lifecycle != Lifecycle::Running {
            return Vec::new();
        }
        let Some(widget) = self.remove_widget(id) else {
            return Vec::new();
        };
        let mut commands = Vec::new();
        self.uncloak_before_monitor_close(id, &mut commands);
        if widget.is_live() {
            commands.push(AppCommand::StopStream(id));
        }
        commands.push(AppCommand::Toast(
            ToastKind::Error,
            crate::i18n::format_text(self.strings().widget_creation_failed, reason),
        ));
        self.append_widget_list_changes(&mut commands);
        commands
    }

    fn remove_widget(&mut self, id: WidgetId) -> Option<WidgetState> {
        self.remembered_sources.remove(&id);
        self.state.widgets.remove(id)
    }
}

pub(super) fn patch(id: WidgetId, patch: WidgetPatch) -> AppCommand {
    AppCommand::ApplyWidgetPatch { id, patch }
}
