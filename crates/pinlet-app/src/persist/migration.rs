use std::{
    fs, io,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use pinlet_core::web::persist_v2::{load_state, LoadOutcome, PersistedWebState};
use pinlet_platform_windows::paths::rename_new_file;

use super::{write_atomic, Publish, WidgetStore};

impl WidgetStore {
    /// Runs on the existing serial IO worker before publishing each new state file.
    pub(super) fn prepare_state_write(&self) -> Result<PersistedWebState, String> {
        let bytes = match fs::read(&self.state_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(PersistedWebState::default())
            }
            Err(error) => return Err(format!("Could not read existing widget state: {error}")),
        };
        match load_state(&bytes) {
            LoadOutcome::Loaded { state, report } => {
                if report.needs_backup {
                    self.back_up_v1(&bytes)
                        .map_err(|error| format!("Could not back up v1 widget state: {error}"))?;
                }
                Ok(PersistedWebState {
                    profile_epoch: state["web"]["profile_epoch"].as_u64().unwrap_or(1) as u32,
                })
            }
            LoadOutcome::Future { found } => {
                let backup = self
                    .quarantine_future(u64::from(found))
                    .map_err(|error| format!("Could not preserve newer widget state: {error}"))?;
                tracing::warn!(path = %backup.display(), "Moved newer widget state aside");
                Ok(PersistedWebState::default())
            }
            LoadOutcome::Corrupt { .. } => Ok(PersistedWebState::default()),
        }
    }

    fn back_up_v1(&self, bytes: &[u8]) -> io::Result<()> {
        let backup = self.state_path.with_file_name("state.json.v1.bak");
        match write_atomic(&backup, bytes, Publish::New) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && backup.is_file() => {
                Ok(())
            }
            result => result,
        }
    }

    pub(super) fn quarantine_future(&self, version: u64) -> io::Result<PathBuf> {
        let mut seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        loop {
            let backup = self
                .state_path
                .with_file_name(format!("state.json.future-{version}-{seconds}"));
            match rename_new_file(&self.state_path, &backup) {
                Ok(()) => return Ok(backup),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    seconds = seconds.checked_add(1).ok_or(error)?;
                }
                Err(error) => return Err(error),
            }
        }
    }
}
