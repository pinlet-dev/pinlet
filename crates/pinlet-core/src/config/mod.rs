//! Pinlet's versioned TOML configuration and local file store.

mod defaults;
mod migrate;
pub mod model;
pub mod store;
mod validate;
pub mod web;

pub use crate::error::ConfigError;
pub use model::{
    AppConfig, AppearanceConfig, CaptureBackendPref, CaptureConfig, DefaultWidgetMode,
    ExportConfig, GeneralConfig, HotkeyConfig, ImageFormat, OcrHoldModifier, RecordingConfig,
    ReduceMotion, SourceClosedPolicy, ThemePref, WidgetDefaults, WidgetLauncherStyle,
    CURRENT_SCHEMA,
};
pub use store::{ConfigStore, ConfigWarning};
pub(crate) use validate::clamp_jpeg_quality;
pub use web::{CompanionConfig, WebConfig, WebRestoreMode};
