use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformPaths {
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub log_dir: PathBuf,
    pub default_save_dir: PathBuf,
    pub default_recording_dir: PathBuf,
    pub exe_path: PathBuf,
    pub web_profile_dir: PathBuf,
    pub native_host_dir: PathBuf,
}
