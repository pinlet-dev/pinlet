use std::path::PathBuf;

use pinlet_core::{
    config::{AppConfig, ImageFormat, OcrHoldModifier, WidgetLauncherStyle},
    i18n::{AppLanguage, ResolvedLanguage},
    recording::RecordingFps,
};

use super::{
    click, click_text, contains, key, navigate, new_ui, paint, take_config, text_bounds,
    SettingsChange, SettingsUi, WindowLayout, SIZE,
};
use crate::{input::NamedKey, PointF};

#[test]
fn general_controls_emit_autostart_language_and_capture_exclusion() {
    let mut expected = AppConfig::default();
    let mut ui = new_ui(expected.clone(), Vec::new());
    assert!(ui.take_changes().is_empty());

    click_text(&mut ui, "Launch at login", 0);
    expected.general.autostart = true;
    assert_eq!(take_config(&mut ui), expected);

    choose(&mut ui, "English", 0, &[NamedKey::End]);
    assert_eq!(
        ui.take_changes(),
        [SettingsChange::SetLanguage(AppLanguage::DeDe)]
    );
    assert!(ui.set_language(AppLanguage::DeDe, ResolvedLanguage::DeDe));
    let german = paint(&mut ui);
    assert!(contains(&german, "Pinlet-Einstellungen"));
    assert!(contains(&german, "Sprache"));
    assert!(contains(&german, "Deutsch"));

    navigate(&mut ui, "Tastenkürzel");
    assert!(contains(&paint(&mut ui), "Screenshot"));
    ui.set_language(AppLanguage::System, ResolvedLanguage::JaJp);
    assert!(contains(&paint(&mut ui), "スクリーンショット"));
    assert!(ui.take_changes().is_empty());
}

#[test]
fn capture_exclusion_toggle_emits_intents_and_updates_the_settings_snapshot() {
    let mut ui = new_ui(AppConfig::default(), Vec::new());
    assert!(ui.set_language(AppLanguage::ZhCn, ResolvedLanguage::ZhCn));
    let strings = ResolvedLanguage::ZhCn.strings();
    let toggle = text_bounds(&mut ui, strings.exclude_from_capture, 0);
    let hint = text_bounds(&mut ui, strings.exclude_from_capture_hint, 0);
    assert!(hint.y >= toggle.bottom());
    assert!(hint.bottom() <= WindowLayout::new(SIZE).body.bottom());
    click_text(&mut ui, strings.exclude_from_capture, 0);
    assert_eq!(
        ui.take_changes(),
        [SettingsChange::SetExcludeFromCapture(false)]
    );

    click_text(&mut ui, strings.launch_at_login, 0);
    assert!(!take_config(&mut ui).general.exclude_from_capture);

    click_text(&mut ui, strings.exclude_from_capture, 0);
    assert_eq!(
        ui.take_changes(),
        [SettingsChange::SetExcludeFromCapture(true)]
    );
}

#[test]
fn general_launcher_style_preview_cards_switch_and_emit_config() {
    let mut expected = AppConfig::default();
    let mut ui = new_ui(expected.clone(), Vec::new());
    assert!(ui.set_language(AppLanguage::ZhCn, ResolvedLanguage::ZhCn));
    expected.general.language = AppLanguage::ZhCn;
    let s = ResolvedLanguage::ZhCn.strings();

    let rendered = paint(&mut ui);
    assert!(contains(&rendered, s.widget_launcher_style));
    assert!(contains(&rendered, s.launcher_style_compact_title));
    assert!(contains(&rendered, s.launcher_style_workspace_title));
    assert!(contains(&rendered, "Pinlet"));

    let compact_title = text_bounds(&mut ui, s.launcher_style_compact_title, 0);
    let workspace_title = text_bounds(&mut ui, s.launcher_style_workspace_title, 0);
    let body = WindowLayout::new(SIZE).body;
    assert!(compact_title.x < workspace_title.x);
    assert!(workspace_title.bottom() <= body.bottom());

    // Clicking the already-selected CompactBar card does not emit redundant config saves.
    click_text(&mut ui, s.launcher_style_compact_title, 0);
    assert!(ui.take_changes().is_empty());

    // Clicking the FullWorkspace card updates config immediately.
    click_text(&mut ui, s.launcher_style_workspace_title, 0);
    expected.general.widget_launcher_style = WidgetLauncherStyle::FullWorkspace;
    assert_eq!(take_config(&mut ui), expected);

    // Switching back to CompactBar emits updated config.
    click_text(&mut ui, s.launcher_style_compact_title, 0);
    expected.general.widget_launcher_style = WidgetLauncherStyle::CompactBar;
    assert_eq!(take_config(&mut ui), expected);
}

#[test]
fn general_default_always_on_top_toggle_updates_config_and_fits_layout() {
    let mut expected = AppConfig::default();
    let mut ui = new_ui(expected.clone(), Vec::new());
    assert!(ui.set_language(AppLanguage::ZhCn, ResolvedLanguage::ZhCn));
    expected.general.language = AppLanguage::ZhCn;
    let s = ResolvedLanguage::ZhCn.strings();

    let toggle = text_bounds(&mut ui, s.default_always_on_top, 0);
    let body = WindowLayout::new(SIZE).body;
    assert!(toggle.y >= body.y && toggle.bottom() <= body.bottom());

    click_text(&mut ui, s.default_always_on_top, 0);
    expected.general.default_always_on_top = false;
    assert_eq!(take_config(&mut ui), expected);

    click_text(&mut ui, s.default_always_on_top, 0);
    expected.general.default_always_on_top = true;
    assert_eq!(take_config(&mut ui), expected);
}

#[test]
fn general_ocr_hold_modifier_switches_between_alt_and_shift_and_fits_layout() {
    let mut expected = AppConfig::default();
    let mut ui = new_ui(expected.clone(), Vec::new());
    assert!(ui.set_language(AppLanguage::ZhCn, ResolvedLanguage::ZhCn));
    expected.general.language = AppLanguage::ZhCn;
    let s = ResolvedLanguage::ZhCn.strings();

    let label = text_bounds(&mut ui, s.ocr_hold_modifier, 0);
    let body = WindowLayout::new(SIZE).body;
    assert!(label.y >= body.y && label.bottom() <= body.bottom());

    click_text(&mut ui, "Shift", 0);
    expected.general.ocr_hold_modifier = OcrHoldModifier::Shift;
    assert_eq!(take_config(&mut ui), expected);

    click_text(&mut ui, "Alt", 0);
    expected.general.ocr_hold_modifier = OcrHoldModifier::Alt;
    assert_eq!(take_config(&mut ui), expected);
}

#[test]
fn recording_and_export_page_controls_dual_folders_fps_format_and_quality() {
    let mut expected = AppConfig::default();
    let mut ui = new_ui(expected.clone(), Vec::new());
    navigate(&mut ui, "Save & Recording");
    let rendered = paint(&mut ui);
    assert!(contains(&rendered, "Pictures / Pinlet (default)"));
    assert!(contains(&rendered, "Videos / Pinlet (default)"));

    click_text(&mut ui, "Change…", 0);
    assert_eq!(ui.take_changes(), [SettingsChange::PickSaveDir]);
    click_text(&mut ui, "Open", 0);
    assert_eq!(ui.take_changes(), [SettingsChange::OpenSaveDir]);

    click_text(&mut ui, "Change…", 1);
    assert_eq!(ui.take_changes(), [SettingsChange::PickRecordingDir]);
    click_text(&mut ui, "Open", 1);
    assert_eq!(ui.take_changes(), [SettingsChange::OpenRecordingDir]);

    let shot_path = PathBuf::from("selected/Pinlet Shots");
    let rec_path = PathBuf::from("selected/Pinlet Videos");
    navigate(&mut ui, "About");
    ui.set_save_dir(shot_path.clone());
    expected.export.save_dir = Some(shot_path.clone());
    assert_eq!(take_config(&mut ui), expected);
    ui.set_save_dir(shot_path);
    ui.set_recording_dir(rec_path.clone());
    expected.recording.save_dir = Some(rec_path.clone());
    assert_eq!(take_config(&mut ui), expected);
    ui.set_recording_dir(rec_path);
    navigate(&mut ui, "Save & Recording");
    let rendered = paint(&mut ui);
    assert!(contains(&rendered, "selected/Pinlet Shots"));
    assert!(contains(&rendered, "selected/Pinlet Videos"));
    assert!(ui.take_changes().is_empty());

    click_text(&mut ui, "60 fps", 0);
    expected.recording.fps = RecordingFps::Fps60;
    assert_eq!(take_config(&mut ui), expected);
    click_text(&mut ui, "30 fps", 0);
    expected.recording.fps = RecordingFps::Fps30;
    assert_eq!(take_config(&mut ui), expected);

    click_text(&mut ui, "JPEG", 0);
    expected.export.format = ImageFormat::Jpeg;
    assert_eq!(take_config(&mut ui), expected);
    set_slider_end(&mut ui, "JPEG quality", false);
    expected.export.jpeg_quality = 50;
    assert_eq!(take_config(&mut ui), expected);
    set_slider_end(&mut ui, "JPEG quality", true);
    expected.export.jpeg_quality = 100;
    assert_eq!(take_config(&mut ui), expected);
}

#[test]
fn all_nine_languages_render_all_four_settings_tabs_cleanly() {
    let mut ui = new_ui(AppConfig::default(), Vec::new());
    for language in AppLanguage::ALL {
        let resolved = language.resolve(Some("en-US"));
        ui.set_language(language, resolved);
        let s = resolved.strings();
        for (tab, expected_text) in [
            (s.general, s.launch_at_login),
            (s.hotkeys, s.hotkey_capture_region),
            (s.recording_export, s.recording_fps),
            (s.about, s.privacy),
        ] {
            navigate(&mut ui, tab);
            let p = paint(&mut ui);
            assert!(contains(&p, tab), "tab {tab:?} missing for {language:?}");
            assert!(
                contains(&p, expected_text),
                "content {expected_text:?} missing for {language:?}"
            );
        }
    }
}

#[test]
fn escape_dismisses_an_open_dropdown_before_requesting_window_close() {
    let mut ui = new_ui(AppConfig::default(), Vec::new());
    click_text(&mut ui, "English", 0);
    assert!(contains(&paint(&mut ui), "简体中文"));
    assert!(key(&mut ui, NamedKey::Escape).redraw);
    assert!(!contains(&paint(&mut ui), "简体中文"));
    assert!(!ui.take_close_requested());
    assert!(ui.take_changes().is_empty());
    key(&mut ui, NamedKey::Escape);
    assert!(ui.take_close_requested());
}

fn choose(ui: &mut SettingsUi, current: &str, occurrence: usize, directions: &[NamedKey]) {
    click_text(ui, current, occurrence);
    for &direction in directions {
        key(ui, direction);
    }
    key(ui, NamedKey::Enter);
}

fn set_slider_end(ui: &mut SettingsUi, label: &str, maximum: bool) {
    let body = WindowLayout::new(SIZE).body;
    let label = text_bounds(ui, label, 0);
    let x = if maximum {
        body.right() - 1.0
    } else {
        body.x + body.w * 0.45 + 1.0
    };
    assert!(click(ui, PointF::new(x, label.y + label.h / 2.0)).redraw);
}
