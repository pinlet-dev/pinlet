use pinlet_core::{config::AppConfig, widget::WidgetState};

pub trait UiHost {
    fn set_web_runtime(&mut self, _runtime: &crate::web::WebRuntimeInfo) {}
    fn set_companion_state(&mut self, _state: &pinlet_core::controller::CompanionState) {}

    /// Creates or focuses settings on the UI thread. A failed open reports closure so state can be reconciled.
    fn open_settings(&mut self, config: AppConfig, widgets: Vec<WidgetState>);

    /// Updates the settings widget list on the UI thread. A closed window is harmless.
    /// Backend rendering failures are handled internally.
    fn update_settings_widgets(&mut self, widgets: Vec<WidgetState>);

    /// Closes settings and drops its resources on the UI thread. An absent window is harmless.
    /// Cleanup failures are handled internally.
    fn close_settings(&mut self);

    /// Reads the settings window state on the UI thread. Infallible.
    fn is_settings_open(&self) -> bool;

    /// Displays an interactive bottom-right completion card for a saved screenshot or recording.
    fn show_notification_card(&mut self, _card: pinlet_core::controller::NotificationCard) {}

    /// Opens the minimal native URL prompt for creating a live web widget.
    fn open_url_prompt(&mut self) {}

    /// Closes the URL prompt if open.
    fn close_url_prompt(&mut self) {}
}
