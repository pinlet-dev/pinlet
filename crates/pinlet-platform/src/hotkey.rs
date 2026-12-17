use pinlet_core::hotkey::{HotkeyAction, HotkeySpec};

pub use pinlet_core::controller::HotkeyError;

/// Owns registrations and emits hotkey events from the UI thread.
pub trait GlobalHotkeyManager {
    /// Registers a hotkey on the UI thread. Returns a conflict, invalid-key or platform error.
    fn register(&mut self, action: HotkeyAction, spec: HotkeySpec) -> Result<(), HotkeyError>;

    /// Removes a registration on the UI thread. An absent registration is a no-op.
    /// The backend handles native cleanup failures.
    fn unregister(&mut self, action: HotkeyAction);

    /// Clears all registrations on the UI thread. The backend handles native cleanup failures.
    fn unregister_all(&mut self);

    /// Probes and immediately releases a registration on the UI thread.
    /// Returns a conflict, invalid-key or platform error.
    fn probe(&mut self, spec: HotkeySpec) -> Result<(), HotkeyError>;

    /// Adds the selection-scoped Escape hotkey on the UI thread.
    /// Returns an error if the platform cannot register it.
    fn register_temporary_escape(&mut self) -> Result<(), HotkeyError>;

    /// Releases the temporary registration on the UI thread.
    /// Cleanup failures are handled by the backend, and an absent registration is harmless.
    fn unregister_temporary_escape(&mut self);
}
