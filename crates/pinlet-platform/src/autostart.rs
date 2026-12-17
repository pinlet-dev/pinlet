pub trait AutostartService {
    /// Queries registration on the UI thread. Returns false when registration cannot be confirmed.
    fn is_enabled(&self) -> bool;

    /// Changes registration on the UI thread. Returns a diagnostic if the platform rejects the change.
    fn set_enabled(&mut self, on: bool) -> Result<(), String>;
}
