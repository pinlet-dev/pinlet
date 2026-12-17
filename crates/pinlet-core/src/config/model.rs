use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::hotkey::{HotkeyAction, HotkeySpec};
use crate::i18n::AppLanguage;
use crate::recording::RecordingFps;
use crate::widget::{Opacity, RefreshRate};

use super::{defaults::default_true, WebConfig};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub schema_version: u32,
    pub general: GeneralConfig,
    pub hotkeys: HotkeyConfig,
    pub widget: WidgetDefaults,
    pub capture: CaptureConfig,
    pub export: ExportConfig,
    #[serde(default)]
    pub recording: RecordingConfig,
    pub appearance: AppearanceConfig,
    pub web: Box<WebConfig>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    #[serde(default)]
    pub language: AppLanguage,
    #[serde(default = "default_true")]
    pub exclude_from_capture: bool,
    #[serde(default = "default_true")]
    pub default_always_on_top: bool,
    pub autostart: bool,
    pub restore_widgets_on_start: bool,
    #[serde(default)]
    pub widget_launcher_style: WidgetLauncherStyle,
    #[serde(default)]
    pub ocr_hold_modifier: OcrHoldModifier,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    #[serde(alias = "capture_region")]
    pub begin_selection: HotkeySpec,
    /// Legacy v1 field kept for serde compatibility; no longer registered globally in v2.2.
    pub toggle_click_through_all: HotkeySpec,
    /// Legacy v1 field kept for serde compatibility; no longer registered globally in v2.2.
    pub toggle_visibility_all: HotkeySpec,
    #[serde(alias = "realtime_capture")]
    pub begin_web_selection: HotkeySpec,
    /// Legacy v2.0–v2.2 field kept for serde compatibility; no longer registered globally.
    #[serde(alias = "toggle_interactive")]
    pub toggle_web_interactive: HotkeySpec,
    /// Global hotkey to enter static screen magnification and freehand annotation mode.
    #[serde(default = "super::defaults::default_screen_annotate_hotkey")]
    pub begin_screen_annotate: HotkeySpec,
}

impl HotkeyConfig {
    /// The 2 core global hotkeys: regular screenshot and live widget.
    pub const fn core_bindings(&self) -> [(HotkeyAction, HotkeySpec); 2] {
        [
            (HotkeyAction::BeginSelection, self.begin_selection),
            (HotkeyAction::BeginWebSelection, self.begin_web_selection),
        ]
    }

    /// All active global hotkeys registered by the application.
    pub const fn active_bindings(&self) -> [(HotkeyAction, HotkeySpec); 3] {
        [
            (HotkeyAction::BeginSelection, self.begin_selection),
            (HotkeyAction::BeginWebSelection, self.begin_web_selection),
            (
                HotkeyAction::BeginScreenAnnotate,
                self.begin_screen_annotate,
            ),
        ]
    }

    /// Conflicts involving the added Web actions in registration order.
    pub fn web_conflicts(&self) -> Vec<(HotkeyAction, HotkeySpec)> {
        let mut used = vec![
            self.begin_selection,
            self.toggle_click_through_all,
            self.toggle_visibility_all,
        ];
        let mut conflicts = Vec::new();
        for (action, spec) in [
            (
                HotkeyAction::ToggleWebInteractive,
                self.toggle_web_interactive,
            ),
            (HotkeyAction::BeginWebSelection, self.begin_web_selection),
        ] {
            if used.contains(&spec) {
                conflicts.push((action, spec));
            } else {
                used.push(spec);
            }
        }
        conflicts
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetDefaults {
    pub default_mode: DefaultWidgetMode,
    pub default_opacity: Opacity,
    pub wheel_opacity_step: f32,
    pub always_on_top: bool,
    pub lock_aspect: bool,
    pub live_refresh: RefreshRate,
    pub on_source_closed: SourceClosedPolicy,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureConfig {
    pub backend: CaptureBackendPref,
    pub prefer_window_capture: bool,
    pub show_cursor: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportConfig {
    /// When omitted, the app uses the platform's Pictures directory.
    pub save_dir: Option<PathBuf>,
    pub format: ImageFormat,
    pub jpeg_quality: u8,
    pub also_copy_when_saving: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordingConfig {
    /// When omitted, the app uses the platform's Videos/Pinlet directory.
    #[serde(default)]
    pub save_dir: Option<PathBuf>,
    pub fps: RecordingFps,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme: ThemePref,
    pub accent_hex: String,
    pub reduce_motion: ReduceMotion,
}

pub const CURRENT_SCHEMA: u32 = 2;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultWidgetMode {
    Live,
    Snapshot,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceClosedPolicy {
    Keep,
    #[serde(rename = "close")]
    CloseWidget,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureBackendPref {
    Auto,
    DesktopDuplication,
    GdiPolling,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFormat {
    Png,
    Jpeg,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePref {
    System,
    Light,
    Dark,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetLauncherStyle {
    #[default]
    CompactBar,
    FullWorkspace,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OcrHoldModifier {
    #[default]
    Alt,
    Shift,
}

impl OcrHoldModifier {
    /// Returns `true` when the configured hold modifier key is currently pressed.
    pub const fn is_held(self, alt_down: bool, shift_down: bool) -> bool {
        match self {
            Self::Alt => alt_down,
            Self::Shift => shift_down,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReduceMotion {
    System,
    Always,
    Never,
}
