pub use pinlet_core::controller::{ToastKind, TrayMenuModel};

/// Owns the tray entry and dispatches tray commands through the event sink.
pub trait TrayService {
    fn set_web_modes(
        &mut self,
        _widgets: std::collections::HashSet<pinlet_core::widget::WidgetId>,
        _interactive: Option<pinlet_core::widget::WidgetId>,
    ) {
    }

    fn set_dormant_web_widgets(
        &mut self,
        _: std::collections::HashSet<pinlet_core::widget::WidgetId>,
    ) {
    }

    /// Installs the tray entry on the UI thread. Returns a diagnostic if the platform rejects installation.
    fn install(&mut self, model: &TrayMenuModel) -> Result<(), String>;

    /// Updates the menu model on the UI thread. Native update failures are handled internally.
    fn update(&mut self, model: &TrayMenuModel);

    /// Requests a notification on the UI thread. Unavailable notifications are handled internally.
    fn toast(&mut self, kind: ToastKind, text: &str);

    /// Removes the tray entry on the UI thread. An absent entry is harmless, and cleanup failures are handled internally.
    fn remove(&mut self);
}
