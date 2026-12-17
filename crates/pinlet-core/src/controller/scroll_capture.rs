//! Pure reducer transitions for manual wheel-driven scrolling screenshots.

use crate::{
    geometry::{MonitorId, ScreenRect},
    i18n::format_text,
};

use super::{AppCommand, AppController, Interactive, ScrollCaptureOutcome, ToastKind};

impl AppController {
    pub(super) fn begin_scroll_capture(
        &mut self,
        monitor: MonitorId,
        rect: ScreenRect,
    ) -> Vec<AppCommand> {
        if rect.is_empty() {
            return Vec::new();
        }
        self.state.interactive = Interactive::ScrollCapturing;
        vec![AppCommand::BeginScrollCapture {
            monitor,
            rect,
            accent: self.selection_accent(),
        }]
    }

    pub(super) fn scroll_capture_completed(
        &mut self,
        outcome: ScrollCaptureOutcome,
    ) -> Vec<AppCommand> {
        self.state.interactive = Interactive::Idle;
        match outcome {
            ScrollCaptureOutcome::Cancelled => Vec::new(),
            ScrollCaptureOutcome::Failed(reason) => vec![AppCommand::Toast(
                ToastKind::Error,
                format_text(self.strings().capture_failed, reason),
            )],
            ScrollCaptureOutcome::Copy(image) => self.copy_annotated_view(image),
            ScrollCaptureOutcome::Save(image) => self.save_annotated_view(image),
            ScrollCaptureOutcome::Pin { monitor, image } => self.pin_annotated_view(monitor, image),
        }
    }
}
