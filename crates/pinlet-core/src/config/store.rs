use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use thiserror::Error;

use crate::{error::ConfigError, i18n::AppLanguage};

use super::{migrate, validate, AppConfig, CURRENT_SCHEMA};

// Serialize the read, backup and install sequence within this process.
static CONFIG_FILES: Mutex<()> = Mutex::new(());
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Error)]
pub enum ConfigWarning {
    #[error("recovered configuration with defaults after moving the damaged file to {backup_path:?}: {cause}")]
    Recovered {
        backup_path: PathBuf,
        #[source]
        cause: ConfigError,
    },
    #[error("configuration values were repaired")]
    Repaired,
    #[error("configuration schema {from} was migrated to schema {to}")]
    Migrated { from: u32, to: u32 },
}

pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Loads, initializes, or recovers the configuration at this path.
    /// Valid files with repaired values are returned with a warning for the caller to save.
    pub fn load(&self) -> Result<(AppConfig, Option<ConfigWarning>), ConfigError> {
        self.load_with_initial_language(None)
    }

    /// Loads, initializes, or recovers the configuration at this path.
    /// When `config.toml` does not yet exist (first run), seeds `general.language`
    /// with `initial_language` before writing the newly created configuration file.
    pub fn load_with_initial_language(
        &self,
        initial_language: Option<AppLanguage>,
    ) -> Result<(AppConfig, Option<ConfigWarning>), ConfigError> {
        let _guard = CONFIG_FILES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let mut defaults = AppConfig::default();
                if let Some(language) = initial_language {
                    defaults.general.language = language;
                }
                self.stage(&defaults)?.replace(&self.path)?;
                return Ok((defaults, None));
            }
            Err(error) => return Err(ConfigError::io("read configuration", &self.path, error)),
        };

        match self.decode(&bytes) {
            Err(cause @ (ConfigError::Parse { .. } | ConfigError::InvalidEncoding { .. })) => {
                let defaults = AppConfig::default();
                let pending = self.stage(&defaults)?;
                let backup_path = self.back_up_damaged_file()?;
                pending.replace(&self.path)?;
                Ok((
                    defaults,
                    Some(ConfigWarning::Recovered { backup_path, cause }),
                ))
            }
            result => result,
        }
    }

    /// Syncs a temporary file in the destination directory before replacing the target.
    pub fn save(&self, cfg: &AppConfig) -> Result<(), ConfigError> {
        let _guard = CONFIG_FILES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        migrate::check_supported(i64::from(cfg.schema_version))?;
        self.stage(&cfg.clone().validated())?.replace(&self.path)
    }

    fn decode(&self, bytes: &[u8]) -> Result<(AppConfig, Option<ConfigWarning>), ConfigError> {
        let text = std::str::from_utf8(bytes).map_err(|source| ConfigError::InvalidEncoding {
            path: self.path.clone(),
            source,
        })?;
        let mut table = text
            .parse::<toml::Table>()
            .map_err(|source| self.parse_error(source))?;
        let migrated = migrate::migrate(&mut table)?;
        let normalized = validate::normalize_toml(&mut table);
        let parsed: AppConfig = toml::Value::Table(table)
            .try_into()
            .map_err(|source| self.parse_error(source))?;
        let repaired = parsed.clone().validated();
        let warning = migrated
            .map(|from| ConfigWarning::Migrated {
                from,
                to: CURRENT_SCHEMA,
            })
            .or_else(|| (normalized || parsed != repaired).then_some(ConfigWarning::Repaired));
        Ok((repaired, warning))
    }

    fn parse_error(&self, source: toml::de::Error) -> ConfigError {
        ConfigError::Parse {
            path: self.path.clone(),
            source: Box::new(source),
        }
    }

    fn stage(&self, cfg: &AppConfig) -> Result<PendingWrite, ConfigError> {
        let text = toml::to_string_pretty(cfg).map_err(|source| ConfigError::Serialize {
            path: self.path.clone(),
            source: Box::new(source),
        })?;
        let parent = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)
            .map_err(|error| ConfigError::io("create configuration directory", parent, error))?;

        loop {
            let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = self.with_suffix(&format!(".{}-{serial}.tmp", std::process::id()))?;
            let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(ConfigError::io(
                        "create temporary configuration file",
                        &path,
                        error,
                    ))
                }
            };
            let pending = PendingWrite {
                path,
                replaced: false,
            };
            let write = file
                .write_all(text.as_bytes())
                .and_then(|()| file.sync_all());
            // Close the handle before replacement or cleanup on Windows.
            drop(file);
            write.map_err(|error| {
                ConfigError::io(
                    "write and sync temporary configuration file",
                    &pending.path,
                    error,
                )
            })?;
            return Ok(pending);
        }
    }

    fn back_up_damaged_file(&self) -> Result<PathBuf, ConfigError> {
        let mut seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        loop {
            let backup = self.with_suffix(&format!(".bad-{seconds}"))?;
            match fs::symlink_metadata(&backup) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    fs::rename(&self.path, &backup).map_err(|error| {
                        ConfigError::io("back up damaged configuration", &self.path, error)
                    })?;
                    return Ok(backup);
                }
                Err(error) => {
                    return Err(ConfigError::io(
                        "check configuration backup",
                        &backup,
                        error,
                    ))
                }
                Ok(_) => {
                    seconds = seconds.checked_add(1).ok_or_else(|| {
                        ConfigError::io(
                            "choose a configuration backup",
                            &backup,
                            io::Error::new(
                                io::ErrorKind::AlreadyExists,
                                "no unused backup timestamp",
                            ),
                        )
                    })?;
                }
            }
        }
    }

    fn with_suffix(&self, suffix: &str) -> Result<PathBuf, ConfigError> {
        let mut name =
            self.path
                .file_name()
                .map(OsString::from)
                .ok_or_else(|| ConfigError::InvalidPath {
                    path: self.path.clone(),
                })?;
        name.push(suffix);
        Ok(self.path.with_file_name(name))
    }
}

struct PendingWrite {
    path: PathBuf,
    replaced: bool,
}

impl PendingWrite {
    fn replace(mut self, path: &Path) -> Result<(), ConfigError> {
        fs::rename(&self.path, path)
            .map_err(|error| ConfigError::io("replace configuration", path, error))?;
        self.replaced = true;
        Ok(())
    }
}

impl Drop for PendingWrite {
    fn drop(&mut self) {
        if !self.replaced {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use crate::widget::RefreshRate;

    use super::*;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            loop {
                let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!(
                    "pinlet-config-test-{}-{serial}",
                    std::process::id()
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("create test directory at {path:?}: {error}"),
                }
            }
        }

        fn config_path(&self) -> PathBuf {
            self.0.join("config.toml")
        }

        fn assert_no_temp_files(&self) {
            for entry in fs::read_dir(&self.0).unwrap() {
                let name = entry.unwrap().file_name();
                assert!(!name.to_string_lossy().ends_with(".tmp"), "{name:?}");
            }
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn missing_file_creates_parent_directories_and_writes_defaults() {
        let dir = TestDir::new();
        let path = dir.0.join("nested").join("settings").join("config.toml");
        let store = ConfigStore::new(path.clone());
        let (config, warning) = store.load().unwrap();
        assert_eq!(config, AppConfig::default());
        assert!(warning.is_none());
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(toml::from_str::<AppConfig>(&text).unwrap(), config);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        assert!(store.load().unwrap().1.is_none());
    }

    #[test]
    fn damaged_toml_and_invalid_utf8_are_backed_up_byte_for_byte() {
        let dir = TestDir::new();
        let path = dir.config_path();
        let store = ConfigStore::new(path.clone());
        let mut backups = Vec::new();
        for bad in [b"schema_version = [".as_slice(), b"\xff\xfe".as_slice()] {
            fs::write(&path, bad).unwrap();
            let (config, warning) = store.load().unwrap();
            assert_eq!(config, AppConfig::default());
            let Some(ConfigWarning::Recovered { backup_path, cause }) = warning else {
                panic!("missing recovery warning");
            };
            assert!(matches!(
                cause,
                ConfigError::Parse { .. } | ConfigError::InvalidEncoding { .. }
            ));
            assert_eq!(backup_path.parent(), path.parent());
            let name = backup_path.file_name().unwrap().to_str().unwrap();
            assert!(name
                .strip_prefix("config.toml.bad-")
                .unwrap()
                .parse::<u64>()
                .is_ok());
            assert_eq!(fs::read(&backup_path).unwrap(), bad);
            assert_eq!(
                toml::from_str::<AppConfig>(&fs::read_to_string(&path).unwrap()).unwrap(),
                config
            );
            backups.push(backup_path);
        }
        assert_ne!(backups[0], backups[1]);
        assert_eq!(fs::read(&backups[0]).unwrap(), b"schema_version = [");
        dir.assert_no_temp_files();
    }

    #[test]
    fn load_repairs_out_of_range_toml_without_treating_it_as_corrupt() {
        let dir = TestDir::new();
        let path = dir.config_path();
        let store = ConfigStore::new(path.clone());
        let text = r##"schema_version = 2
[widget]
live_refresh = { fps = 300 }
wheel_opacity_step = nan
default_opacity = 0.01
[export]
jpeg_quality = 999
[appearance]
accent_hex = "#bad"
"##;
        fs::write(&path, text).unwrap();
        let (config, warning) = store.load().unwrap();
        assert!(matches!(warning, Some(ConfigWarning::Repaired)));
        assert_eq!(config.widget.live_refresh, RefreshRate::Fps(60));
        assert_eq!(config.widget.wheel_opacity_step, 0.05);
        assert_eq!(config.widget.default_opacity.get(), 0.20);
        assert_eq!(config.export.jpeg_quality, 100);
        assert_eq!(config.appearance.accent_hex, "#4C8DFF");
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        store.save(&config).unwrap();
        let (reloaded, warning) = store.load().unwrap();
        assert_eq!(reloaded, config);
        assert!(warning.is_none());
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }

    #[test]
    fn migrates_legacy_fields_and_preserves_a_newer_version() {
        let dir = TestDir::new();
        let path = dir.config_path();
        let store = ConfigStore::new(path.clone());
        for text in [
            "[general]\nautostart = true",
            "schema_version = 0\n[general]\nautostart = true",
        ] {
            fs::write(&path, text).unwrap();
            let (config, warning) = store.load().unwrap();
            assert_eq!(config.schema_version, CURRENT_SCHEMA);
            assert!(config.general.autostart);
            assert!(matches!(
                warning,
                Some(ConfigWarning::Migrated {
                    from: 0,
                    to: CURRENT_SCHEMA
                })
            ));
        }
        let future = "schema_version = 9999999999\n[future]\nkeep = true\n";
        fs::write(&path, future).unwrap();
        assert!(matches!(
            store.load(),
            Err(ConfigError::UnsupportedSchema {
                found: 9999999999,
                ..
            })
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), future);
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }

    #[test]
    fn language_defaults_in_existing_config_and_round_trips_all_preferences() {
        use crate::i18n::AppLanguage;

        let dir = TestDir::new();
        let path = dir.config_path();
        let store = ConfigStore::new(path.clone());
        for schema in [1, 2] {
            fs::write(
                &path,
                format!("schema_version = {schema}\n[general]\nautostart = true\n"),
            )
            .unwrap();
            let (mut config, _) = store.load().unwrap();
            assert_eq!(config.general.language, AppLanguage::EnUs);
            assert!(config.general.autostart);
            for language in AppLanguage::ALL {
                config.general.language = language;
                store.save(&config).unwrap();
                assert_eq!(store.load().unwrap().0, config);
            }
        }
    }

    #[test]
    fn capture_exclusion_defaults_on_in_legacy_files_and_round_trips() {
        let dir = TestDir::new();
        let path = dir.config_path();
        let store = ConfigStore::new(path.clone());
        for schema in [1, 2] {
            fs::write(
                &path,
                format!("schema_version = {schema}\n[general]\nautostart = true\n"),
            )
            .unwrap();
            let (mut config, _) = store.load().unwrap();
            assert!(config.general.exclude_from_capture);
            assert!(config.general.autostart);
            for enabled in [false, true] {
                config.general.exclude_from_capture = enabled;
                store.save(&config).unwrap();
                assert_eq!(store.load().unwrap().0, config);
            }
        }
    }

    #[test]
    fn concurrent_saves_replace_complete_files_and_clean_up_after_failure() {
        let dir = TestDir::new();
        let store = ConfigStore::new(dir.config_path());
        store.load().unwrap();
        thread::scope(|scope| {
            for quality in [60u8, 70, 80, 90] {
                let store = &store;
                scope.spawn(move || {
                    let mut config = AppConfig::default();
                    config.export.jpeg_quality = quality;
                    store.save(&config).unwrap();
                    let (loaded, warning) = store.load().unwrap();
                    assert!([60, 70, 80, 90].contains(&loaded.export.jpeg_quality));
                    assert!(warning.is_none());
                });
            }
        });
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
        let directory_target = dir.0.join("leave-this-directory");
        fs::create_dir(&directory_target).unwrap();
        let store = ConfigStore::new(directory_target.clone());
        assert!(matches!(
            store.save(&AppConfig::default()),
            Err(ConfigError::Io { .. })
        ));
        assert!(directory_target.is_dir());
        dir.assert_no_temp_files();
    }

    #[test]
    fn load_ignores_legacy_splash_fields_without_error_or_recovery() {
        let dir = TestDir::new();
        let path = dir.config_path();
        let store = ConfigStore::new(path.clone());
        let legacy = r##"schema_version = 2
[general]
autostart = true
show_splash = true
splash_duration_ms = 1300
restore_widgets_on_start = false
"##;
        fs::write(&path, legacy).unwrap();
        let (config, warning) = store.load().unwrap();
        assert!(warning.is_none());
        assert!(config.general.autostart);
        assert!(!config.general.restore_widgets_on_start);
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }

    #[test]
    fn initial_language_seed_applies_only_when_config_is_missing() {
        let dir = TestDir::new();
        let path = dir.config_path();
        let store = ConfigStore::new(path.clone());

        let (seeded, warning) = store
            .load_with_initial_language(Some(AppLanguage::ZhCn))
            .unwrap();
        assert!(warning.is_none());
        assert_eq!(seeded.general.language, AppLanguage::ZhCn);
        let written: AppConfig = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written.general.language, AppLanguage::ZhCn);

        // Subsequent loads must keep the user's saved config and ignore any seed.
        let (reloaded, warning) = store
            .load_with_initial_language(Some(AppLanguage::JaJp))
            .unwrap();
        assert!(warning.is_none());
        assert_eq!(reloaded.general.language, AppLanguage::ZhCn);

        // Missing config without seed preserves default English.
        let dir_default = TestDir::new();
        let default_store = ConfigStore::new(dir_default.config_path());
        let (default_cfg, warning) = default_store.load_with_initial_language(None).unwrap();
        assert!(warning.is_none());
        assert_eq!(default_cfg, AppConfig::default());
        assert_eq!(default_cfg.general.language, AppLanguage::EnUs);
    }
}
