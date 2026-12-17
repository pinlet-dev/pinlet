//! Static Pinlet translations and platform-independent locale resolution.

use std::fmt::Display;

use serde::{Deserialize, Serialize};

mod de_de;
mod en_us;
mod es_es;
mod fr_fr;
mod ja_jp;
mod ko_kr;
mod zh_cn;
mod zh_tw;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AppLanguage {
    System,
    #[default]
    EnUs,
    ZhCn,
    ZhTw,
    JaJp,
    KoKr,
    EsEs,
    FrFr,
    DeDe,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum ResolvedLanguage {
    #[default]
    EnUs,
    ZhCn,
    ZhTw,
    JaJp,
    KoKr,
    EsEs,
    FrFr,
    DeDe,
}

/// File name written next to `pinlet.exe` by the Windows installer to seed the
/// initial language on first run (when `config.toml` does not yet exist).
pub const INSTALL_LANG_FILE: &str = "install_lang.txt";

impl AppLanguage {
    pub const ALL: [Self; 9] = [
        Self::System,
        Self::EnUs,
        Self::ZhCn,
        Self::ZhTw,
        Self::JaJp,
        Self::KoKr,
        Self::EsEs,
        Self::FrFr,
        Self::DeDe,
    ];

    /// Maps an installer wizard language identifier (such as Inno Setup's `{language}`
    /// written into `install_lang.txt`) to the corresponding explicit `AppLanguage`.
    pub fn from_installer_lang(raw: &str) -> Option<Self> {
        let normalized = raw.trim_start_matches('\u{feff}').trim();
        let matches = |token: &str| normalized.eq_ignore_ascii_case(token);
        if matches("english") || matches("en") || matches("en-us") || matches("en_us") {
            Some(Self::EnUs)
        } else if matches("chinesesimp")
            || matches("chinesesimplified")
            || matches("chinese_simplified")
            || matches("zh-cn")
            || matches("zh_cn")
            || matches("zh-hans")
            || matches("zh_hans")
        {
            Some(Self::ZhCn)
        } else if matches("chinesetrad")
            || matches("chinesetraditional")
            || matches("chinese_traditional")
            || matches("zh-tw")
            || matches("zh_tw")
            || matches("zh-hant")
            || matches("zh_hant")
        {
            Some(Self::ZhTw)
        } else if matches("japanese") || matches("ja") || matches("ja-jp") || matches("ja_jp") {
            Some(Self::JaJp)
        } else if matches("korean") || matches("ko") || matches("ko-kr") || matches("ko_kr") {
            Some(Self::KoKr)
        } else if matches("spanish") || matches("es") || matches("es-es") || matches("es_es") {
            Some(Self::EsEs)
        } else if matches("french") || matches("fr") || matches("fr-fr") || matches("fr_fr") {
            Some(Self::FrFr)
        } else if matches("german") || matches("de") || matches("de-de") || matches("de_de") {
            Some(Self::DeDe)
        } else {
            None
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::System => "Follow System / 跟随系统",
            Self::EnUs => "English",
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::JaJp => "日本語",
            Self::KoKr => "한국어",
            Self::EsEs => "Español",
            Self::FrFr => "Français",
            Self::DeDe => "Deutsch",
        }
    }

    pub fn resolve(&self, system_locale: Option<&str>) -> ResolvedLanguage {
        self.explicit()
            .unwrap_or_else(|| ResolvedLanguage::from_locale(system_locale))
    }

    pub const fn explicit(self) -> Option<ResolvedLanguage> {
        match self {
            Self::System => None,
            Self::EnUs => Some(ResolvedLanguage::EnUs),
            Self::ZhCn => Some(ResolvedLanguage::ZhCn),
            Self::ZhTw => Some(ResolvedLanguage::ZhTw),
            Self::JaJp => Some(ResolvedLanguage::JaJp),
            Self::KoKr => Some(ResolvedLanguage::KoKr),
            Self::EsEs => Some(ResolvedLanguage::EsEs),
            Self::FrFr => Some(ResolvedLanguage::FrFr),
            Self::DeDe => Some(ResolvedLanguage::DeDe),
        }
    }
}

impl ResolvedLanguage {
    fn from_locale(locale: Option<&str>) -> Self {
        let mut parts = locale.unwrap_or_default().trim().split(['-', '_']);
        let language = parts.next().unwrap_or_default();
        let matches = |code| language.eq_ignore_ascii_case(code);
        if matches("zh") {
            let script_or_region = parts.next().unwrap_or_default();
            let matches = |code| script_or_region.eq_ignore_ascii_case(code);
            if matches("Hans") || matches("CN") || matches("SG") {
                Self::ZhCn
            } else if matches("Hant") || matches("TW") || matches("HK") {
                Self::ZhTw
            } else {
                Self::EnUs
            }
        } else if matches("ja") {
            Self::JaJp
        } else if matches("ko") {
            Self::KoKr
        } else if matches("es") {
            Self::EsEs
        } else if matches("fr") {
            Self::FrFr
        } else if matches("de") {
            Self::DeDe
        } else {
            Self::EnUs
        }
    }

    pub const fn locale_tag(self) -> &'static str {
        match self {
            Self::EnUs => "en-US",
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::JaJp => "ja-JP",
            Self::KoKr => "ko-KR",
            Self::EsEs => "es-ES",
            Self::FrFr => "fr-FR",
            Self::DeDe => "de-DE",
        }
    }

    pub const fn strings(self) -> &'static I18nStrings {
        match self {
            Self::EnUs => &en_us::STRINGS,
            Self::ZhCn => &zh_cn::STRINGS,
            Self::ZhTw => &zh_tw::STRINGS,
            Self::JaJp => &ja_jp::STRINGS,
            Self::KoKr => &ko_kr::STRINGS,
            Self::EsEs => &es_es::STRINGS,
            Self::FrFr => &fr_fr::STRINGS,
            Self::DeDe => &de_de::STRINGS,
        }
    }
}

/// Inserts a single dynamic value into a translated template.
pub fn format_text(template: &str, value: impl Display) -> String {
    let (prefix, suffix) = template.split_once("{}").unwrap_or((template, ""));
    format!("{prefix}{value}{suffix}")
}

/// Pinlet messages queued before they can be displayed in the current language.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum NoticeText {
    OpenLinkFailed,
    WebProfileLarge,
    ClearProfileFailed,
    ClearCookiesFailed,
    WebDataUnavailable,
    DownloadsDisabled,
    CopyHttpAddress,
    ConfigRepaired,
    ConfigLoadFailed,
    SnapshotCacheFailed,
    ConfigSaveFailed,
    WidgetSaveFailed,
}

impl NoticeText {
    pub fn text(self, strings: &I18nStrings) -> &'static str {
        match self {
            Self::OpenLinkFailed => strings.open_link_failed,
            Self::WebProfileLarge => strings.web_profile_large,
            Self::ClearProfileFailed => strings.clear_profile_failed,
            Self::ClearCookiesFailed => strings.clear_cookies_failed,
            Self::WebDataUnavailable => strings.web_data_unavailable,
            Self::DownloadsDisabled => strings.downloads_disabled,
            Self::CopyHttpAddress => strings.copy_http_address,
            Self::ConfigRepaired => strings.config_repaired,
            Self::ConfigLoadFailed => strings.config_load_failed,
            Self::SnapshotCacheFailed => strings.snapshot_cache_failed,
            Self::ConfigSaveFailed => strings.config_save_failed,
            Self::WidgetSaveFailed => strings.widget_save_failed,
        }
    }
}

pub struct I18nStrings {
    pub settings_title: &'static str,
    pub general: &'static str,
    pub hotkeys: &'static str,
    pub widgets: &'static str,
    pub capture_export: &'static str,
    pub active_widgets: &'static str,
    pub about: &'static str,
    pub web: &'static str,
    pub language: &'static str,
    pub system: &'static str,
    pub light: &'static str,
    pub dark: &'static str,
    pub always: &'static str,
    pub never: &'static str,
    pub launch_at_login: &'static str,
    pub restore_widgets: &'static str,
    pub exclude_from_capture: &'static str,
    pub exclude_from_capture_hint: &'static str,
    pub theme: &'static str,
    pub reduce_motion: &'static str,
    pub start_selection: &'static str,
    pub begin_web_selection: &'static str,
    pub toggle_web_interactive: &'static str,
    pub companion_hotkey_hint: &'static str,
    pub toggle_click_all: &'static str,
    pub toggle_visible_all: &'static str,
    pub press_keys: &'static str,
    pub invalid_hotkey: &'static str,
    pub checking_hotkey: &'static str,
    pub hotkey_available: &'static str,
    pub hotkey_in_use: &'static str,
    pub hotkey_check_failed: &'static str,
    pub keep_widget: &'static str,
    pub close_widget: &'static str,
    pub manual: &'static str,
    pub live: &'static str,
    pub snapshot: &'static str,
    pub always_on_top: &'static str,
    pub lock_aspect: &'static str,
    pub default_mode: &'static str,
    pub default_opacity: &'static str,
    pub wheel_step: &'static str,
    pub live_rate: &'static str,
    pub source_closed: &'static str,
    pub auto: &'static str,
    pub desktop_duplication: &'static str,
    pub gdi_polling: &'static str,
    pub prefer_window: &'static str,
    pub browse: &'static str,
    pub also_copy: &'static str,
    pub capture_backend: &'static str,
    pub save_folder: &'static str,
    pub window_capture_support: &'static str,
    pub default_save_folder: &'static str,
    pub export_format: &'static str,
    pub jpeg_quality: &'static str,
    pub close_all: &'static str,
    pub no_widgets: &'static str,
    pub close: &'static str,
    pub hide: &'static str,
    pub show: &'static str,
    pub unlock: &'static str,
    pub lock: &'static str,
    pub stop_click_through: &'static str,
    pub click_through: &'static str,
    pub open_repository: &'static str,
    pub source_repository: &'static str,
    pub repository_unavailable: &'static str,
    pub privacy: &'static str,
    pub immediate: &'static str,
    pub dormant: &'static str,
    pub cyan: &'static str,
    pub blue: &'static str,
    pub mint: &'static str,
    pub amber: &'static str,
    pub violet: &'static str,
    pub off: &'static str,
    pub all_cookies: &'static str,
    pub enable_web: &'static str,
    pub interactive_after_pin: &'static str,
    pub clear_web_data: &'static str,
    pub webview_download: &'static str,
    pub enable_companion: &'static str,
    pub extension_folder: &'static str,
    pub max_web_widgets: &'static str,
    pub startup_restore: &'static str,
    pub interactive_glow: &'static str,
    pub webview_checking: &'static str,
    pub webview_version: &'static str,
    pub webview_missing: &'static str,
    pub webview_disabled: &'static str,
    pub sign_out_all: &'static str,
    pub cookie_policy: &'static str,
    pub companion_off: &'static str,
    pub companion_listening: &'static str,
    pub companion_error: &'static str,
    pub pin_region: &'static str,
    pub pin_web_region: &'static str,
    pub load_widget: &'static str,
    pub interactive: &'static str,
    pub hide_all: &'static str,
    pub show_all: &'static str,
    pub click_through_all: &'static str,
    pub settings_menu: &'static str,
    pub about_pinlet: &'static str,
    pub quit: &'static str,
    pub resume: &'static str,
    pub pause: &'static str,
    pub switch_snapshot: &'static str,
    pub switch_live: &'static str,
    pub refresh_now: &'static str,
    pub opacity: &'static str,
    pub lock_position: &'static str,
    pub restore_from_tray: &'static str,
    pub reset_size: &'static str,
    pub copy_clipboard: &'static str,
    pub save_as: &'static str,
    pub reload_page: &'static str,
    pub mute_page: &'static str,
    pub open_browser: &'static str,
    pub copy_link: &'static str,
    pub reload: &'static str,
    pub select_region: &'static str,
    pub cancel: &'static str,
    pub picker_loading: &'static str,
    pub picker_drag: &'static str,
    pub viewport: &'static str,
    pub selection_hint: &'static str,
    pub select_option: &'static str,
    pub saved_to: &'static str,
    pub widget_creation_failed: &'static str,
    pub no_widget_ids: &'static str,
    pub no_export_ids: &'static str,
    pub no_capture_display: &'static str,
    pub copy_url_first: &'static str,
    pub web_widget_limit: &'static str,
    pub invalid_web_selection: &'static str,
    pub invalid_web_placement: &'static str,
    pub place_web_widget_failed: &'static str,
    pub runtime_required: &'static str,
    pub web_config_disabled: &'static str,
    pub turn_off_click_through: &'static str,
    pub focus_widget_failed: &'static str,
    pub refresh_login: &'static str,
    pub no_preview_ids: &'static str,
    pub crop_preview_failed: &'static str,
    pub open_link_failed: &'static str,
    pub web_profile_large: &'static str,
    pub clear_profile_failed: &'static str,
    pub clear_cookies_failed: &'static str,
    pub web_data_unavailable: &'static str,
    pub downloads_disabled: &'static str,
    pub copy_http_address: &'static str,
    pub config_repaired: &'static str,
    pub config_load_failed: &'static str,
    pub autostart_failed: &'static str,
    pub snapshot_cache_failed: &'static str,
    pub config_save_failed: &'static str,
    pub widget_save_failed: &'static str,
    pub extension_open_failed: &'static str,
    pub hotkey_unavailable: &'static str,
    pub copy_link_failed: &'static str,
    pub capture_failed: &'static str,
    pub export_failed: &'static str,
    pub picker_failed: &'static str,
    pub preview_failed: &'static str,
    pub engine_failed: &'static str,
    pub companion_failed: &'static str,
    pub register_hotkey_failed: &'static str,
    pub legacy_pin_notice: &'static str,
    pub picker_title: &'static str,
    pub paused: &'static str,
    pub minimized: &'static str,
    pub source_window_closed: &'static str,
    pub capture_paused: &'static str,
    pub unavailable: &'static str,
    pub page_unavailable: &'static str,
    pub reduced_quality: &'static str,
    pub loading: &'static str,
    pub newer_widget_state_moved: &'static str,
    pub newer_widget_state_preserved: &'static str,
    pub widgets_not_restored: &'static str,
    pub widget_save_folder: &'static str,
    pub recording_export: &'static str,
    pub hotkey_capture_region: &'static str,
    pub hotkey_realtime_capture: &'static str,
    pub hotkey_toggle_interactive: &'static str,
    pub recording_fps: &'static str,
    pub tray_capture_region: &'static str,
    pub tray_realtime_capture: &'static str,
    pub tray_record_region: &'static str,
    pub tray_record_fullscreen: &'static str,
    pub toolbar_capture: &'static str,
    pub toolbar_ocr_region: &'static str,
    pub toolbar_record_region: &'static str,
    pub toolbar_record_fullscreen: &'static str,
    pub rec_pause: &'static str,
    pub rec_resume: &'static str,
    pub rec_stop_save: &'static str,
    pub rec_cancel: &'static str,
    pub rec_saved_to: &'static str,
    pub rec_failed: &'static str,
    pub rec_cancelled: &'static str,
    pub annotating_badge: &'static str,
    pub screenshot_folder: &'static str,
    pub recording_folder: &'static str,
    pub default_recording_folder: &'static str,
    pub change_folder: &'static str,
    pub open_folder: &'static str,
    pub url_prompt_title: &'static str,
    pub url_prompt_hint: &'static str,
    pub url_prompt_confirm: &'static str,
    pub url_prompt_invalid: &'static str,
    pub screenshot_saved_title: &'static str,
    pub screenshot_saved_hint: &'static str,
    pub recording_saved_title: &'static str,
    pub open_folder_locate: &'static str,
    pub play_preview: &'static str,
    pub web_toolbar_edit: &'static str,
    pub web_toolbar_lock: &'static str,
    pub web_toolbar_refresh: &'static str,
    pub web_toolbar_close: &'static str,
    pub monitor_hide_source: &'static str,
    pub monitor_restore_source: &'static str,
    pub monitor_source_closed_frozen: &'static str,
    pub monitor_capture_unavailable: &'static str,
    pub web_enter_interactive: &'static str,
    pub web_exit_interactive: &'static str,
    pub web_enable_audio: &'static str,
    pub web_mute_audio: &'static str,
    pub web_back: &'static str,
    pub web_reset_scale: &'static str,
    pub picker_address_placeholder: &'static str,
    pub picker_start_title: &'static str,
    pub picker_start_hint: &'static str,
    pub picker_step_1_title: &'static str,
    pub picker_step_1_desc: &'static str,
    pub picker_step_2_title: &'static str,
    pub picker_step_2_desc: &'static str,
    pub picker_step_3_title: &'static str,
    pub picker_step_3_desc: &'static str,
    pub picker_quick_sites: &'static str,
    pub monitor_minimize_tip: &'static str,
    pub monitor_source_minimized_banner: &'static str,
    pub launcher_input_placeholder: &'static str,
    pub widget_launcher_style: &'static str,
    pub launcher_style_compact_title: &'static str,
    pub launcher_style_compact_desc: &'static str,
    pub launcher_style_workspace_title: &'static str,
    pub launcher_style_workspace_desc: &'static str,
    pub default_always_on_top: &'static str,
    pub window_always_on_top: &'static str,
    pub picker_pin_top: &'static str,
    pub hotkey_screen_annotate: &'static str,
    pub annotate_tool_move: &'static str,
    pub annotate_tool_brush: &'static str,
    pub annotate_tool_arrow: &'static str,
    pub annotate_tool_rect: &'static str,
    pub annotate_tool_mosaic: &'static str,
    pub annotate_tool_text: &'static str,
    pub annotate_tool_eraser: &'static str,
    pub annotate_tool_color_picker: &'static str,
    pub annotate_color: &'static str,
    pub annotate_color_red: &'static str,
    pub annotate_color_orange: &'static str,
    pub annotate_color_yellow: &'static str,
    pub annotate_color_green: &'static str,
    pub annotate_color_cyan: &'static str,
    pub annotate_color_blue: &'static str,
    pub annotate_color_purple: &'static str,
    pub annotate_color_black: &'static str,
    pub annotate_color_white: &'static str,
    pub annotate_width: &'static str,
    pub annotate_width_thin: &'static str,
    pub annotate_width_medium: &'static str,
    pub annotate_width_thick: &'static str,
    pub annotate_undo: &'static str,
    pub annotate_clear: &'static str,
    pub annotate_copy: &'static str,
    pub annotate_save: &'static str,
    pub annotate_pin: &'static str,
    pub annotate_exit: &'static str,
    pub annotate_copied_toast: &'static str,
    pub ocr_hold_modifier: &'static str,
    pub ocr_copied_toast: &'static str,
    pub ocr_region_copied_toast: &'static str,
    pub ocr_no_text_toast: &'static str,
    pub color_copied_toast: &'static str,
    pub scroll_capture: &'static str,
    pub scroll_confirm: &'static str,
    pub scroll_copy: &'static str,
    pub scroll_save: &'static str,
    pub scroll_pin: &'static str,
    pub scroll_cancel: &'static str,
    pub scroll_lost_overlap: &'static str,
    pub scroll_hint: &'static str,
    pub scroll_max_height: &'static str,
    pub tooltip_ocr_hold_key: &'static str,
    pub tooltip_hotkey_capture: &'static str,
    pub tooltip_hotkey_widget: &'static str,
    pub tooltip_hotkey_annotate: &'static str,
}

#[cfg(test)]
mod tests;
