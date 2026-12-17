use super::{web_state::WebNotice, AppCommand, AppController, ToastKind, WebCommand};
use crate::{
    config::AppConfig,
    web::{
        input_mode::{EnterVia, ExitReason, ModeRequest},
        WebUrl,
    },
    widget::{SourceHealth, WidgetId},
};

impl AppController {
    pub(super) fn web_runtime_notice(&mut self) -> Vec<AppCommand> {
        let message = if self.state.config.web.enabled {
            self.strings().runtime_required
        } else {
            self.strings().web_config_disabled
        };
        self.web_notice_once(WebNotice::Runtime, ToastKind::Warn, message)
    }

    pub(super) fn web_runtime_download(&self) -> Vec<AppCommand> {
        WebUrl::parse("https://developer.microsoft.com/microsoft-edge/webview2/#download-section")
            .into_iter()
            .map(|url| AppCommand::Web(WebCommand::OpenExternal { url }))
            .collect()
    }

    pub(super) fn web_tray_toggle(&mut self, id: WidgetId) -> Vec<AppCommand> {
        let req = if self.state.web.interactive == Some(id) {
            ModeRequest::Exit(ExitReason::MenuToggle)
        } else {
            ModeRequest::Enter(EnterVia::Tray)
        };
        self.web_mode(id, req)
    }

    pub(super) fn web_settings_changed(&mut self, next: &AppConfig) -> Vec<AppCommand> {
        if !self.state.config.web.enabled || next.web.enabled {
            return Vec::new();
        }
        let mut commands = self.web_cancel_picker();
        commands.extend(self.web_exit_interactive(ExitReason::Hidden));
        let ids: Vec<_> = self.state.web.modes.keys().copied().collect();
        for id in ids {
            if let Some(state) = self.state.widgets.get_mut(id) {
                state.health = SourceHealth::PausedByUser;
            }
            self.web_before_close(id, &mut commands);
            commands.push(AppCommand::DestroyWidget(id));
        }
        if self.state.settings_open {
            commands.push(AppCommand::UpdateSettingsWidgets(
                self.state.widgets.iter().cloned().collect(),
            ));
        }
        commands
    }
}
