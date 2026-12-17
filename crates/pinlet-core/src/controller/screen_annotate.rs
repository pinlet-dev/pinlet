//! Pure reducer transitions for static screen magnification and freehand annotation.

use crate::{
    geometry::MonitorId,
    i18n::format_text,
    image::CpuImage,
    screen_annotate::place_pinned_snapshot_frame,
    web::input_mode::ExitReason,
    widget::{Interaction, WidgetId, WidgetMode, WidgetState},
};

use super::{
    command::NotificationCard, AppCommand, AppController, ExportOutcome, ExportSource,
    ExportTarget, Interactive, ScreenAnnotateOutcome, ToastKind,
};

impl AppController {
    pub(super) fn handle_export_finished(
        &mut self,
        request_id: u64,
        result: Result<ExportOutcome, String>,
    ) -> Vec<AppCommand> {
        match result {
            Ok(ExportOutcome::File(path)) => {
                if self.screenshot_export_ids.remove(&request_id) {
                    vec![AppCommand::ShowNotificationCard(
                        NotificationCard::ScreenshotSaved { path },
                    )]
                } else {
                    vec![AppCommand::Toast(
                        ToastKind::Info,
                        format_text(self.strings().saved_to, path.display()),
                    )]
                }
            }
            Ok(ExportOutcome::Clipboard) => {
                if self.clipboard_toast_export_ids.remove(&request_id) {
                    vec![AppCommand::Toast(
                        ToastKind::Info,
                        self.strings().annotate_copied_toast.to_owned(),
                    )]
                } else {
                    Vec::new()
                }
            }
            Err(reason) => {
                self.screenshot_export_ids.remove(&request_id);
                self.clipboard_toast_export_ids.remove(&request_id);
                vec![AppCommand::Toast(
                    ToastKind::Error,
                    format_text(self.strings().export_failed, reason),
                )]
            }
        }
    }

    pub(super) fn handle_screen_annotate_hotkey(&mut self) -> Vec<AppCommand> {
        match self.state.interactive {
            Interactive::ScreenAnnotating => {
                self.state.interactive = Interactive::Idle;
                vec![AppCommand::CancelScreenAnnotate]
            }
            Interactive::Selecting => {
                let mut commands = vec![AppCommand::CancelSelection];
                commands.extend(self.start_screen_annotate());
                commands
            }
            Interactive::ScrollCapturing => {
                let mut commands = vec![AppCommand::CancelScrollCapture];
                commands.extend(self.start_screen_annotate());
                commands
            }
            Interactive::Idle => self.start_screen_annotate(),
        }
    }

    fn start_screen_annotate(&mut self) -> Vec<AppCommand> {
        let mut commands = self.web_exit_interactive(ExitReason::OtherWidgetEntered);
        commands.extend(self.web_cancel_picker());
        self.state.interactive = Interactive::ScreenAnnotating;
        commands.push(AppCommand::BeginScreenAnnotate {
            desktop: self.state.desktop.clone(),
        });
        commands
    }

    pub(super) fn screen_annotate_completed(
        &mut self,
        outcome: ScreenAnnotateOutcome,
    ) -> Vec<AppCommand> {
        self.state.interactive = Interactive::Idle;
        match outcome {
            ScreenAnnotateOutcome::Cancelled => Vec::new(),
            ScreenAnnotateOutcome::Failed(reason) => vec![AppCommand::Toast(
                ToastKind::Error,
                format_text(self.strings().capture_failed, reason),
            )],
            ScreenAnnotateOutcome::Copy(image) => self.copy_annotated_view(image),
            ScreenAnnotateOutcome::Save(image) => self.save_annotated_view(image),
            ScreenAnnotateOutcome::Pin { monitor, image } => {
                self.pin_annotated_view(monitor, image)
            }
        }
    }

    pub(super) fn copy_annotated_view(&mut self, image: Box<CpuImage>) -> Vec<AppCommand> {
        if image.size.is_empty() {
            return Vec::new();
        }
        let cmd = self.export_command(ExportSource::Image(image), ExportTarget::Clipboard);
        if let AppCommand::Export(req) = &cmd {
            self.clipboard_toast_export_ids.insert(req.request_id);
        }
        vec![cmd]
    }

    pub(super) fn save_annotated_view(&mut self, image: Box<CpuImage>) -> Vec<AppCommand> {
        if image.size.is_empty() {
            return Vec::new();
        }
        let commands = self.export_commands(ExportSource::Image(image), true, false);
        for cmd in &commands {
            if let AppCommand::Export(req) = cmd {
                if matches!(req.target, ExportTarget::File { .. }) {
                    self.screenshot_export_ids.insert(req.request_id);
                }
            }
        }
        commands
    }

    pub(super) fn pin_annotated_view(
        &mut self,
        monitor: MonitorId,
        image: Box<CpuImage>,
    ) -> Vec<AppCommand> {
        if image.size.is_empty() {
            return Vec::new();
        }
        let id = self.widget_ids.alloc();
        if id == WidgetId::EXHAUSTED {
            return vec![AppCommand::Toast(
                ToastKind::Error,
                self.strings().no_widget_ids.to_owned(),
            )];
        }
        let work_area = self
            .state
            .desktop
            .get(monitor)
            .or_else(|| self.state.desktop.primary())
            .map_or_else(|| self.state.desktop.bounds(), |m| m.work_area);
        let frame = self
            .state
            .desktop
            .clamp_rect_visible(&place_pinned_snapshot_frame(work_area, image.size));
        let mut widget = WidgetState::from_selection(
            id,
            frame,
            WidgetMode::Snapshot,
            &self.state.config.widget,
            self.now_unix_ms,
        );
        widget.source_size = image.size;
        widget.always_on_top = true;
        widget.interaction = Interaction::Normal;
        widget.lock_aspect = true;
        widget.recompute_scale();
        let mut commands = vec![AppCommand::CreateSnapshotWidget {
            state: Box::new(widget.clone()),
            image,
        }];
        self.state.widgets.insert(widget);
        self.append_widget_list_changes(&mut commands);
        commands
    }
}
