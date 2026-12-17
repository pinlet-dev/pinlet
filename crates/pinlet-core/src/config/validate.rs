use crate::hotkey::HotkeySpec;
use crate::widget::Opacity;

use super::{AppConfig, AppearanceConfig, HotkeyConfig, CURRENT_SCHEMA};

const JPEG_MIN_QUALITY: u8 = 50;
const JPEG_MAX_QUALITY: u8 = 100;

impl AppConfig {
    pub fn validated(mut self) -> Self {
        self.schema_version = CURRENT_SCHEMA;
        self.widget.wheel_opacity_step = if self.widget.wheel_opacity_step.is_nan() {
            Opacity::DEFAULT_STEP
        } else {
            self.widget.wheel_opacity_step.clamp(0.01, 0.25)
        };
        self.widget.live_refresh = self.widget.live_refresh.clamped();
        self.export.jpeg_quality = clamp_jpeg_quality(self.export.jpeg_quality);

        let defaults = HotkeyConfig::default();
        self.hotkeys = HotkeyConfig {
            begin_selection: valid_hotkey_or(
                self.hotkeys.begin_selection,
                defaults.begin_selection,
            ),
            toggle_click_through_all: valid_hotkey_or(
                self.hotkeys.toggle_click_through_all,
                defaults.toggle_click_through_all,
            ),
            toggle_visibility_all: valid_hotkey_or(
                self.hotkeys.toggle_visibility_all,
                defaults.toggle_visibility_all,
            ),
            begin_web_selection: valid_hotkey_or(
                self.hotkeys.begin_web_selection,
                defaults.begin_web_selection,
            ),
            toggle_web_interactive: valid_hotkey_or(
                self.hotkeys.toggle_web_interactive,
                defaults.toggle_web_interactive,
            ),
            begin_screen_annotate: valid_hotkey_or(
                self.hotkeys.begin_screen_annotate,
                defaults.begin_screen_annotate,
            ),
        };

        self.appearance.accent_hex = normalized_hex(&self.appearance.accent_hex)
            .unwrap_or_else(|| AppearanceConfig::default().accent_hex);
        self.web = Box::new(self.web.validated());
        self
    }
}

pub(super) fn normalized_hex(value: &str) -> Option<String> {
    let value = value.trim();
    value
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map(|_| value.to_ascii_uppercase())
}

/// Clamps integer inputs before deserializing into narrower Rust types.
/// Also detects opacity repairs performed by the Opacity newtype.
pub(super) fn normalize_toml(table: &mut toml::Table) -> bool {
    let mut changed = false;
    if let Some(widget) = section(table, "widget") {
        changed |= normalize_opacity(widget);
        if let Some(refresh) = section(widget, "live_refresh") {
            changed |= clamp_integer(refresh, "fps", 1, 60);
        }
    }
    if let Some(export) = section(table, "export") {
        changed |= clamp_integer(
            export,
            "jpeg_quality",
            i64::from(JPEG_MIN_QUALITY),
            i64::from(JPEG_MAX_QUALITY),
        );
    }
    changed | super::web::normalize_toml(table)
}

pub(crate) fn clamp_jpeg_quality(value: u8) -> u8 {
    value.clamp(JPEG_MIN_QUALITY, JPEG_MAX_QUALITY)
}

fn valid_hotkey_or(hotkey: HotkeySpec, default: HotkeySpec) -> HotkeySpec {
    if hotkey.is_valid_global() {
        hotkey
    } else {
        default
    }
}

pub(super) fn section<'a>(table: &'a mut toml::Table, name: &str) -> Option<&'a mut toml::Table> {
    table.get_mut(name)?.as_table_mut()
}

pub(super) fn clamp_integer(table: &mut toml::Table, name: &str, min: i64, max: i64) -> bool {
    let Some(toml::Value::Integer(value)) = table.get_mut(name) else {
        return false;
    };
    let fixed = (*value).clamp(min, max);
    let changed = fixed != *value;
    *value = fixed;
    changed
}

fn normalize_opacity(widget: &mut toml::Table) -> bool {
    let Some(value) = widget.get_mut("default_opacity") else {
        return false;
    };
    let raw = match value {
        toml::Value::Float(value) => *value as f32,
        toml::Value::Integer(value) => *value as f32,
        _ => return false,
    };
    let fixed = Opacity::new(raw).get();
    if fixed == raw {
        return false;
    }
    *value = toml::Value::Float(f64::from(fixed));
    true
}

#[cfg(test)]
mod tests {
    use crate::hotkey::{Key, Modifiers};
    use crate::widget::RefreshRate;

    use super::*;

    #[test]
    fn validates_typed_values_and_repairs_invalid_global_hotkeys() {
        let mut config = AppConfig::default();
        config.widget.wheel_opacity_step = f32::INFINITY;
        config.widget.live_refresh = RefreshRate::Fps(0);
        config.export.jpeg_quality = 0;
        config.appearance.accent_hex = " #a0b1c2 ".to_owned();
        config.hotkeys.begin_selection = HotkeySpec {
            modifiers: Modifiers::SHIFT,
            key: Key::Char('P'),
        };
        let fixed = config.validated();
        assert_eq!(fixed.widget.wheel_opacity_step, 0.25);
        assert_eq!(fixed.widget.live_refresh, RefreshRate::Fps(1));
        assert_eq!(fixed.export.jpeg_quality, 50);
        assert_eq!(fixed.appearance.accent_hex, "#A0B1C2");
        assert_eq!(
            fixed.hotkeys.begin_selection,
            HotkeyConfig::default().begin_selection
        );
        assert_eq!(fixed.clone().validated(), fixed);
    }
}
