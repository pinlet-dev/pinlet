use crate::{
    config::SourceClosedPolicy,
    geometry::{MonitorId, ScreenRect, VirtualDesktop},
    widget::{LiveSource, RefreshRate, SourceHealth, WidgetId, WidgetMode, WidgetState},
};

use super::{
    widgets::patch, AppCommand, AppController, CaptureSource, Interactive, Lifecycle, StreamId,
    StreamRequest, StreamStatus, WidgetPatch,
};

const NO_DISPLAY: &str = "No display is available for this capture";

impl AppController {
    pub(super) fn stream_event(&mut self, id: WidgetId, status: StreamStatus) -> Vec<AppCommand> {
        if status == StreamStatus::SourceClosed {
            if let Some(commands) = self.handle_monitor_source_closed(id) {
                return commands;
            }
        }
        if matches!(&status, StreamStatus::Fatal { .. }) && !self.is_window_monitor(id) {
            if let Some(commands) = self.fallback_window_capture(id) {
                return commands;
            }
        }
        let Some(widget) = self
            .state
            .widgets
            .get_mut(id)
            .filter(|widget| widget.is_live() && widget.web_clip().is_none())
        else {
            return Vec::new();
        };
        if status == StreamStatus::SourceClosed
            && self.state.config.widget.on_source_closed == SourceClosedPolicy::CloseWidget
        {
            return self.close_widgets([id]);
        }
        if widget.health == SourceHealth::SourceClosed {
            return Vec::new();
        }
        let fatal = matches!(status, StreamStatus::Fatal { .. });
        let closed_window = status == StreamStatus::SourceClosed
            && matches!(&widget.mode, WidgetMode::Live(LiveSource::Window { .. }));
        let paused = widget.health == SourceHealth::PausedByUser;
        let health = match status {
            StreamStatus::SourceClosed => SourceHealth::SourceClosed,
            StreamStatus::Fatal { reason } => SourceHealth::Unsupported { reason },
            StreamStatus::Recovering { reason } if !paused => SourceHealth::CaptureLost { reason },
            StreamStatus::Recovered | StreamStatus::SourceRestored if !paused => SourceHealth::Ok,
            StreamStatus::SourceMinimized if !paused => SourceHealth::SourceMinimized,
            StreamStatus::Started
                if matches!(
                    widget.health,
                    SourceHealth::CaptureLost { .. } | SourceHealth::Unsupported { .. }
                ) =>
            {
                SourceHealth::Ok
            }
            _ => return Vec::new(),
        };
        if widget.health == health {
            return if fatal {
                vec![AppCommand::StopStream(id)]
            } else {
                Vec::new()
            };
        }
        widget.health = health.clone();
        match &health {
            SourceHealth::SourceMinimized => self.sync_monitor_minimized(id, true),
            SourceHealth::Ok => self.sync_monitor_minimized(id, false),
            _ => {}
        }
        let badge = patch(
            id,
            WidgetPatch {
                health: Some(health),
                ..WidgetPatch::default()
            },
        );
        if fatal || closed_window {
            vec![AppCommand::StopStream(id), badge]
        } else {
            vec![badge]
        }
    }

    fn fallback_window_capture(&mut self, id: WidgetId) -> Option<Vec<AppCommand>> {
        let mut widget = self.state.widgets.get(id)?.clone();
        let WidgetMode::Live(LiveSource::Window {
            fallback_region, ..
        }) = widget.mode
        else {
            return None;
        };
        if widget.health == SourceHealth::SourceClosed {
            return None;
        }
        replace_live_source(&mut widget, self.screen_source(fallback_region, None)?);
        let mut commands = vec![AppCommand::StopStream(id)];
        if widget.health != SourceHealth::PausedByUser && widget.health != SourceHealth::Ok {
            widget.health = SourceHealth::Ok;
            commands.push(patch(
                id,
                WidgetPatch {
                    health: Some(SourceHealth::Ok),
                    ..WidgetPatch::default()
                },
            ));
        }
        self.append_started_stream(&widget, &mut commands);
        self.state.widgets.insert(widget);
        commands.push(self.persist_widgets());
        self.append_settings_widgets(&mut commands);
        Some(commands)
    }

    pub(super) fn displays_changed(&mut self, desktop: VirtualDesktop) -> Vec<AppCommand> {
        let previous = std::mem::replace(&mut self.state.desktop, desktop);
        if self.state.lifecycle != Lifecycle::Running {
            return Vec::new();
        }
        let mut commands = self.web_cancel_picker();
        if self.state.interactive == Interactive::Selecting {
            self.state.interactive = Interactive::Idle;
            commands.push(AppCommand::CancelSelection);
        } else if self.state.interactive == Interactive::ScreenAnnotating {
            self.state.interactive = Interactive::Idle;
            commands.push(AppCommand::CancelScreenAnnotate);
        } else if self.state.interactive == Interactive::ScrollCapturing {
            self.state.interactive = Interactive::Idle;
            commands.push(AppCommand::CancelScrollCapture);
        }
        for id in self.widget_ids_in_order() {
            let Some(mut widget) = self.state.widgets.get(id).cloned() else {
                continue;
            };
            let old_web_frame = self.web_frame(id);
            widget.frame = self.state.desktop.clamp_rect_visible(&widget.frame);
            let previous_health = widget.health.clone();
            let stream_commands = self.reconcile_stream(&mut widget, &previous, false);
            widget.recompute_scale();
            let health = (widget.health != previous_health).then(|| widget.health.clone());
            commands.push(patch(
                id,
                WidgetPatch {
                    frame: Some(widget.frame),
                    health,
                    ..WidgetPatch::default()
                },
            ));
            commands.extend(stream_commands);
            self.state.widgets.insert(widget);
            self.web_append_geometry(id, old_web_frame, &mut commands);
        }
        commands.push(self.persist_widgets());
        self.append_settings_widgets(&mut commands);
        commands
    }

    /// Restarts active widget streams after resume, session unlock or backend recovery.
    /// Window and device resources are managed by the backend.
    pub fn restart_live_streams(&mut self) -> Vec<AppCommand> {
        if self.state.lifecycle != Lifecycle::Running {
            return Vec::new();
        }
        let mut commands = Vec::new();
        for id in self.widget_ids_in_order() {
            let Some(mut widget) = self
                .state
                .widgets
                .get(id)
                .filter(|widget| widget.is_live() && widget.web_clip().is_none())
                .cloned()
            else {
                continue;
            };
            let previous_health = widget.health.clone();
            let stream_commands = self.reconcile_stream(&mut widget, &self.state.desktop, true);
            if widget.health != previous_health {
                commands.push(patch(
                    id,
                    WidgetPatch {
                        health: Some(widget.health.clone()),
                        ..WidgetPatch::default()
                    },
                ));
            }
            commands.extend(stream_commands);
            self.state.widgets.insert(widget);
        }
        commands
    }

    fn reconcile_stream(
        &self,
        widget: &mut WidgetState,
        previous: &VirtualDesktop,
        force_restart: bool,
    ) -> Vec<AppCommand> {
        let WidgetMode::Live(current) = &widget.mode else {
            return Vec::new();
        };
        if widget.health == SourceHealth::SourceClosed || current.is_web() {
            return Vec::new();
        }
        let Some(next) = self.available_source(current) else {
            if widget.health != SourceHealth::PausedByUser {
                widget.health = SourceHealth::CaptureLost {
                    reason: NO_DISPLAY.to_owned(),
                };
            }
            return vec![AppCommand::StopStream(widget.id)];
        };
        let restart_region = match &next {
            LiveSource::ScreenRegion { monitor, .. } => {
                previous.get(*monitor) != self.state.desktop.get(*monitor)
                    || matches!(widget.health, SourceHealth::Unsupported { .. })
            }
            LiveSource::Window { .. } | LiveSource::WebClip(_) => false,
        };
        if force_restart || *current != next || restart_region {
            replace_live_source(widget, next);
            let mut commands = vec![AppCommand::StopStream(widget.id)];
            self.append_started_stream(widget, &mut commands);
            commands
        } else {
            vec![AppCommand::UpdateStream {
                id: widget.id,
                max_fps: Some(self.capture_fps(widget.refresh)),
                paused: None,
            }]
        }
    }

    pub(super) fn restore_widgets(&mut self) -> Vec<AppCommand> {
        let widgets = std::mem::take(&mut self.restored_widgets);
        if !self.state.config.general.restore_widgets_on_start {
            return Vec::new();
        }
        let mut commands = Vec::new();
        for mut widget in widgets {
            if widget.id == WidgetId::EXHAUSTED || self.state.widgets.get(widget.id).is_some() {
                continue;
            }
            self.widget_ids.seed_after(widget.id);
            widget.frame = self.state.desktop.clamp_rect_visible(&widget.frame);
            if widget.web_clip().is_some() {
                widget.recompute_scale();
                self.web_restore_widget(widget, &mut commands);
                continue;
            }
            let mut can_stream = false;
            if let WidgetMode::Live(source) = &widget.mode {
                if let Some(source) = self.available_source(source) {
                    replace_live_source(&mut widget, source);
                    can_stream = true;
                } else {
                    widget.health = SourceHealth::CaptureLost {
                        reason: NO_DISPLAY.to_owned(),
                    };
                }
            }
            widget.recompute_scale();
            commands.push(AppCommand::CreateWidget {
                state: widget.clone(),
                initial_frame_from_selection: false,
            });
            if can_stream {
                self.append_started_stream(&widget, &mut commands);
            }
            self.state.widgets.insert(widget);
        }
        commands
    }

    pub(super) fn available_source(&self, source: &LiveSource) -> Option<LiveSource> {
        match source {
            LiveSource::ScreenRegion { monitor, rect } => self.screen_source(*rect, Some(*monitor)),
            LiveSource::Window { .. }
                if self.capabilities.window_bound_capture || self.window_capture_pending =>
            {
                Some(source.clone())
            }
            LiveSource::Window {
                fallback_region, ..
            } => self.screen_source(*fallback_region, None),
            LiveSource::WebClip(_) => None,
        }
    }

    pub(super) fn screen_source(
        &self,
        rect: ScreenRect,
        preferred: Option<MonitorId>,
    ) -> Option<LiveSource> {
        let monitor = preferred
            .and_then(|id| self.state.desktop.get(id))
            .filter(|monitor| monitor.bounds.intersect(&rect).is_some())
            .or_else(|| self.state.desktop.monitor_for_rect(&rect))?;
        let rect = rect.clamp_inside(&monitor.bounds);
        (!rect.is_empty()).then_some(LiveSource::ScreenRegion {
            monitor: monitor.id,
            rect,
        })
    }

    fn append_started_stream(&self, widget: &WidgetState, commands: &mut Vec<AppCommand>) {
        let Some(AppCommand::StartStream { id, mut request }) = self.start_stream_for(widget)
        else {
            return;
        };
        let paused = widget.health == SourceHealth::PausedByUser;
        let fps = request.max_fps;
        if paused {
            // The executor applies pause before restoring the configured rate,
            // so the new subscription cannot copy an automatic frame first.
            request.max_fps = 0;
        }
        commands.push(AppCommand::StartStream { id, request });
        if paused {
            commands.push(AppCommand::UpdateStream {
                id,
                max_fps: Some(fps),
                paused: Some(true),
            });
        }
    }

    pub(super) fn start_stream_for(&self, widget: &WidgetState) -> Option<AppCommand> {
        let WidgetMode::Live(source) = &widget.mode else {
            return None;
        };
        let source = match source {
            LiveSource::ScreenRegion { monitor, rect } => CaptureSource::ScreenRegion {
                monitor: *monitor,
                rect: *rect,
            },
            LiveSource::Window { window, crop, .. } => CaptureSource::Window {
                window: *window,
                crop: *crop,
            },
            LiveSource::WebClip(_) => return None,
        };
        Some(AppCommand::StartStream {
            id: widget.id,
            request: StreamRequest {
                id: StreamId(widget.id.0),
                source,
                max_fps: self.capture_fps(widget.refresh),
                include_cursor: self.state.config.capture.show_cursor,
            },
        })
    }

    fn capture_fps(&self, refresh: RefreshRate) -> u8 {
        match refresh.clamped() {
            RefreshRate::Manual => 0,
            RefreshRate::Fps(fps) => {
                let limit = self.capabilities.max_capture_fps;
                if limit == 0 {
                    fps
                } else {
                    fps.min(limit)
                }
            }
        }
    }
}

pub(super) fn replace_live_source(widget: &mut WidgetState, source: LiveSource) {
    widget.source_size = match &source {
        LiveSource::ScreenRegion { rect, .. } => rect.size(),
        LiveSource::Window { crop, .. } => crop.size(),
        LiveSource::WebClip(_) => widget.source_size,
    };
    widget.mode = WidgetMode::Live(source);
    widget.recompute_scale();
}
