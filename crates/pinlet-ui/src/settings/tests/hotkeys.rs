use pinlet_core::{config::AppConfig, controller::HotkeyError, hotkey::HotkeySpec};

use super::{
    click_text, contains, input, key, navigate, new_ui, paint, take_config, SettingsChange,
    SettingsUi,
};
use crate::{
    input::{Key, Modifiers, NamedKey},
    Theme, UiInput,
};

#[test]
fn two_core_hotkeys_apply_probe_results_detect_conflicts_and_reset_to_defaults() {
    let mut ui = new_ui(AppConfig::default(), Vec::new());
    navigate(&mut ui, "Hotkeys");
    let p = paint(&mut ui);
    assert!(contains(&p, "Ctrl+Alt+P"));
    assert!(contains(&p, "Ctrl+Alt+W"));
    assert!(!contains(&p, "Ctrl+Alt+I"));
    assert!(!contains(&p, "Ctrl+Alt+L"));
    assert!(!contains(&p, "Ctrl+Alt+H"));
    assert!(contains(&p, "Regular screenshot"));
    assert!(contains(&p, "Live Widget"));

    // Conflict from OS probe displays danger notice.
    click_text(&mut ui, "Ctrl+Alt+P", 0);
    assert!(contains(&paint(&mut ui), "Press keys…"));
    record(&mut ui, 'Q');
    let first = spec("Ctrl+Alt+Q");
    assert_eq!(ui.take_changes(), [SettingsChange::ProbeHotkey(first)]);
    ui.set_hotkey_probe_result(first, Err(HotkeyError::Conflict));
    assert!(ui.take_changes().is_empty());
    let p = paint(&mut ui);
    assert!(contains(&p, "Ctrl+Alt+P"));
    assert!(p
        .texts()
        .any(|(text, _, style)| text == "Ctrl+Alt+Q is in use"
            && style.color == Theme::dark().danger));

    // Re-record and accept both bindings.
    click_text(&mut ui, "Ctrl+Alt+P", 0);
    record(&mut ui, 'Q');
    assert_eq!(ui.take_changes(), [SettingsChange::ProbeHotkey(first)]);
    ui.set_hotkey_probe_result(first, Ok(()));
    assert_eq!(take_config(&mut ui).hotkeys.begin_selection, first);

    let second = spec("Ctrl+Alt+Y");
    click_text(&mut ui, "Ctrl+Alt+W", 0);
    record(&mut ui, 'Y');
    assert_eq!(ui.take_changes(), [SettingsChange::ProbeHotkey(second)]);
    ui.set_hotkey_probe_result(second, Ok(()));
    assert_eq!(take_config(&mut ui).hotkeys.begin_web_selection, second);

    // Local duplicate conflict across the 2 bindings is rejected immediately.
    click_text(&mut ui, "Ctrl+Alt+Q", 0);
    record(&mut ui, 'Y');
    assert!(ui.take_changes().is_empty());
    assert!(contains(&paint(&mut ui), "Ctrl+Alt+Y is in use"));

    // Backspace resets to default.
    let default = AppConfig::default().hotkeys.begin_selection;
    key(&mut ui, NamedKey::Backspace);
    assert_eq!(ui.take_changes(), [SettingsChange::ProbeHotkey(default)]);
    ui.set_hotkey_probe_result(default, Ok(()));
    assert_eq!(take_config(&mut ui).hotkeys.begin_selection, default);
}

#[test]
fn canceling_and_recapturing_a_chord_waits_for_its_previous_probe_result() {
    let mut ui = new_ui(AppConfig::default(), Vec::new());
    navigate(&mut ui, "Hotkeys");
    click_text(&mut ui, "Ctrl+Alt+P", 0);
    record(&mut ui, 'R');
    let candidate = spec("Ctrl+Alt+R");
    assert_eq!(ui.take_changes(), [SettingsChange::ProbeHotkey(candidate)]);
    assert!(key(&mut ui, NamedKey::Escape).redraw);
    assert!(!ui.take_close_requested());
    click_text(&mut ui, "Ctrl+Alt+P", 0);
    record(&mut ui, 'R');
    assert!(ui.take_changes().is_empty());
    ui.set_hotkey_probe_result(spec("Ctrl+Alt+Z"), Ok(()));
    assert!(ui.take_changes().is_empty());

    ui.set_hotkey_probe_result(candidate, Ok(()));
    assert_eq!(ui.take_changes(), [SettingsChange::ProbeHotkey(candidate)]);
    assert!(contains(&paint(&mut ui), "Ctrl+Alt+P"));
    ui.set_hotkey_probe_result(candidate, Ok(()));
    assert_eq!(take_config(&mut ui).hotkeys.begin_selection, candidate);
}

#[test]
fn screen_annotate_hotkey_displays_records_and_detects_local_conflicts() {
    let mut ui = new_ui(AppConfig::default(), Vec::new());
    navigate(&mut ui, "Hotkeys");
    let p = paint(&mut ui);
    assert!(contains(&p, "Screen Magnify & Annotate"));
    assert!(contains(&p, "Ctrl+Alt+Z"));

    // Duplicate with existing Ctrl+Alt+P is rejected locally.
    click_text(&mut ui, "Ctrl+Alt+Z", 0);
    record(&mut ui, 'P');
    assert!(ui.take_changes().is_empty());
    assert!(contains(&paint(&mut ui), "Ctrl+Alt+P is in use"));

    // Re-record to Ctrl+Alt+M and accept.
    let next = spec("Ctrl+Alt+M");
    click_text(&mut ui, "Ctrl+Alt+Z", 0);
    record(&mut ui, 'M');
    assert_eq!(ui.take_changes(), [SettingsChange::ProbeHotkey(next)]);
    ui.set_hotkey_probe_result(next, Ok(()));
    assert_eq!(take_config(&mut ui).hotkeys.begin_screen_annotate, next);

    // Backspace resets to Ctrl+Alt+Z.
    let default = AppConfig::default().hotkeys.begin_screen_annotate;
    key(&mut ui, NamedKey::Backspace);
    assert_eq!(ui.take_changes(), [SettingsChange::ProbeHotkey(default)]);
    ui.set_hotkey_probe_result(default, Ok(()));
    assert_eq!(take_config(&mut ui).hotkeys.begin_screen_annotate, default);
}

fn record(ui: &mut SettingsUi, ch: char) {
    assert!(
        input(
            ui,
            UiInput::KeyDown {
                key: Key::Char(ch),
                modifiers: Modifiers::CTRL | Modifiers::ALT,
                repeat: false,
            }
        )
        .redraw
    );
}

fn spec(value: &str) -> HotkeySpec {
    value.parse().unwrap()
}
