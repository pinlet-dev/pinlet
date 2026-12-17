use crate::hotkey::{HotkeySpec, Key, Modifiers};
use crate::widget::{Opacity, RefreshRate};

use super::model::{
    AppConfig, AppearanceConfig, CaptureBackendPref, CaptureConfig, DefaultWidgetMode,
    ExportConfig, GeneralConfig, HotkeyConfig, ImageFormat, OcrHoldModifier, RecordingConfig,
    ReduceMotion, SourceClosedPolicy, ThemePref, WidgetDefaults, WidgetLauncherStyle,
    CURRENT_SCHEMA,
};

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA,
            general: GeneralConfig::default(),
            hotkeys: HotkeyConfig::default(),
            widget: WidgetDefaults::default(),
            capture: CaptureConfig::default(),
            export: ExportConfig::default(),
            recording: RecordingConfig::default(),
            appearance: AppearanceConfig::default(),
            web: Box::default(),
        }
    }
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            language: Default::default(),
            exclude_from_capture: default_true(),
            default_always_on_top: default_true(),
            autostart: false,
            restore_widgets_on_start: false,
            widget_launcher_style: WidgetLauncherStyle::default(),
            ocr_hold_modifier: OcrHoldModifier::default(),
        }
    }
}

pub(super) const fn default_true() -> bool {
    true
}

pub(super) fn default_screen_annotate_hotkey() -> HotkeySpec {
    HotkeySpec {
        modifiers: Modifiers::CTRL | Modifiers::ALT,
        key: Key::Char('Z'),
    }
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        let pinlet_hotkey = |key| HotkeySpec {
            modifiers: Modifiers::CTRL | Modifiers::ALT,
            key: Key::Char(key),
        };
        Self {
            begin_selection: pinlet_hotkey('P'),
            toggle_click_through_all: pinlet_hotkey('L'),
            toggle_visibility_all: pinlet_hotkey('H'),
            begin_web_selection: pinlet_hotkey('W'),
            toggle_web_interactive: pinlet_hotkey('I'),
            begin_screen_annotate: default_screen_annotate_hotkey(),
        }
    }
}

impl Default for WidgetDefaults {
    fn default() -> Self {
        Self {
            default_mode: DefaultWidgetMode::Live,
            default_opacity: Opacity::default(),
            wheel_opacity_step: Opacity::DEFAULT_STEP,
            always_on_top: true,
            lock_aspect: true,
            live_refresh: RefreshRate::Fps(10),
            on_source_closed: SourceClosedPolicy::Keep,
        }
    }
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            backend: CaptureBackendPref::Auto,
            prefer_window_capture: true,
            show_cursor: false,
        }
    }
}

impl Default for ExportConfig {
    fn default() -> Self {
        Self {
            save_dir: None,
            format: ImageFormat::Png,
            jpeg_quality: 90,
            also_copy_when_saving: false,
        }
    }
}

impl Default for RecordingConfig {
    fn default() -> Self {
        Self {
            save_dir: None,
            fps: crate::recording::RecordingFps::Fps30,
        }
    }
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme: ThemePref::System,
            accent_hex: "#4C8DFF".to_owned(),
            reduce_motion: ReduceMotion::System,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_toml_matches_the_defaults() {
        let reference = r##"
schema_version = 2
[general]
autostart = false
restore_widgets_on_start = false
[hotkeys]
begin_selection = "Ctrl+Alt+P"
toggle_click_through_all = "Ctrl+Alt+L"
toggle_visibility_all = "Ctrl+Alt+H"
[widget]
default_mode = "live"
default_opacity = 1.0
wheel_opacity_step = 0.05
always_on_top = true
lock_aspect = true
live_refresh = { fps = 10 }
on_source_closed = "keep"
[capture]
backend = "auto"
prefer_window_capture = true
show_cursor = false
[export]
format = "png"
jpeg_quality = 90
also_copy_when_saving = false
[appearance]
theme = "system"
accent_hex = "#4C8DFF"
reduce_motion = "system"
"##;
        assert_eq!(
            toml::from_str::<AppConfig>(reference).unwrap(),
            AppConfig::default()
        );
        assert_eq!(
            toml::from_str::<AppConfig>("").unwrap(),
            AppConfig::default()
        );
    }

    #[test]
    fn accepts_documented_nondefault_spellings_and_windows_paths() {
        let config: AppConfig = toml::from_str(
            r#"
[widget]
default_mode = "snapshot"
live_refresh = "manual"
on_source_closed = "close"
[capture]
backend = "desktop_duplication"
[export]
format = "jpeg"
save_dir = 'C:\Users\you\Pictures\Pinlet'
[appearance]
theme = "dark"
reduce_motion = "always"
"#,
        )
        .unwrap();
        assert_eq!(config.widget.default_mode, DefaultWidgetMode::Snapshot);
        assert_eq!(config.widget.live_refresh, RefreshRate::Manual);
        assert_eq!(
            config.widget.on_source_closed,
            SourceClosedPolicy::CloseWidget
        );
        assert_eq!(
            config.capture.backend,
            CaptureBackendPref::DesktopDuplication
        );
        assert_eq!(config.export.format, ImageFormat::Jpeg);
        assert_eq!(
            config.export.save_dir,
            Some(std::path::PathBuf::from(r"C:\Users\you\Pictures\Pinlet"))
        );
        assert_eq!(config.appearance.theme, ThemePref::Dark);
        assert_eq!(config.appearance.reduce_motion, ReduceMotion::Always);
    }

    #[test]
    fn ocr_hold_modifier_defaults_to_alt_and_round_trips_toml() {
        assert_eq!(
            GeneralConfig::default().ocr_hold_modifier,
            OcrHoldModifier::Alt
        );
        assert_eq!(
            toml::from_str::<AppConfig>("[general]\nautostart = true\n")
                .unwrap()
                .general
                .ocr_hold_modifier,
            OcrHoldModifier::Alt
        );

        let mut cfg = AppConfig::default();
        cfg.general.ocr_hold_modifier = OcrHoldModifier::Shift;
        let encoded = toml::to_string(&cfg).unwrap();
        assert!(encoded.contains("ocr_hold_modifier = \"shift\""));
        let decoded: AppConfig = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded.general.ocr_hold_modifier, OcrHoldModifier::Shift);

        let alt_cfg: AppConfig =
            toml::from_str("[general]\nocr_hold_modifier = \"alt\"\n").unwrap();
        assert_eq!(alt_cfg.general.ocr_hold_modifier, OcrHoldModifier::Alt);
    }

    #[test]
    fn default_language_is_english_on_first_run() {
        use crate::i18n::{AppLanguage, ResolvedLanguage};

        let config = AppConfig::default();
        assert_eq!(config.general.language, AppLanguage::EnUs);
        assert_eq!(
            config.general.language.resolve(Some("zh-CN")),
            ResolvedLanguage::EnUs
        );
        assert_eq!(
            config.general.language.resolve(None),
            ResolvedLanguage::EnUs
        );
        assert_eq!(
            toml::from_str::<AppConfig>("").unwrap().general.language,
            AppLanguage::EnUs
        );
    }

    #[test]
    fn legacy_splash_fields_in_toml_are_ignored_cleanly() {
        let legacy = r#"
schema_version = 2
[general]
autostart = true
show_splash = true
splash_duration_ms = 1300
restore_widgets_on_start = false
"#;
        let parsed: AppConfig = toml::from_str(legacy).unwrap();
        let mut expected = AppConfig::default();
        expected.general.autostart = true;
        assert_eq!(parsed, expected);
    }
}
