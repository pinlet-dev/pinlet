use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

use pinlet_core::{
    config::{AppConfig, ConfigStore, ConfigWarning, WebConfig, WebRestoreMode, CURRENT_SCHEMA},
    controller::{
        AppCommand, AppController, AppEvent, PlatformCapabilities, SelectionOutcome, WebEvent,
    },
    geometry::{MonitorId, ScreenRect},
    hotkey::{HotkeyAction, HotkeySpec, Modifiers},
    web::{
        input_mode::{EnterVia, ModeRequest, WebInputMode},
        persist_v2::{load_state, migrate_state, LoadOutcome},
        CookiePolicy,
    },
    widget::{
        persist::{PersistedState, PersistedWidget, PersistedWidgetMode},
        Interaction, WidgetId, WidgetState,
    },
};
use serde_json::{json, Value};

use super::{desktop, spec};

const EMPTY: &[u8] = include_bytes!("../../../../testdata/state_v1_empty.json");
const REGION: &[u8] = include_bytes!("../../../../testdata/state_v1_screen_region.json");
const MIXED: &[u8] = include_bytes!("../../../../testdata/state_v1_mixed.json");
const ARRAY: &[u8] = include_bytes!("../../../../testdata/state_v1_bare_array.json");

fn migrated(bytes: &[u8]) -> Value {
    let LoadOutcome::Loaded { state, .. } = load_state(bytes) else {
        panic!("expected valid state")
    };
    state
}

fn web_widget() -> WidgetState {
    WidgetState::from_web_clip(
        WidgetId(30),
        spec(),
        ScreenRect::new(-500, 30, 800, 450),
        1.25,
        &Default::default(),
        200,
    )
}

fn web_state() -> Value {
    json!({
        "schema_version": 2,
        "saved_by": "2.0.0",
        "widgets": [PersistedWidget::from(&web_widget())],
        "web": { "profile_epoch": 8 },
    })
}

fn restore(widgets: Vec<WidgetState>, enabled: bool) -> AppController {
    let mut config = AppConfig::default();
    config.general.restore_widgets_on_start = true;
    let mut ctrl = AppController::new(config, desktop());
    ctrl.set_capabilities(PlatformCapabilities {
        web_widgets: enabled,
        ..Default::default()
    });
    ctrl.set_restored_widgets(widgets);
    ctrl.handle(AppEvent::Boot {
        autostart_launch: false,
    });
    ctrl
}

#[test]
fn m01_bare_array_migrates_and_loads_legacy_snapshot() {
    let state = migrated(ARRAY);
    assert_eq!(state["schema_version"], 2);
    assert_eq!(
        state["widgets"],
        serde_json::from_slice::<Value>(ARRAY).unwrap()
    );
    let (typed, warnings) = PersistedState::decode_json(ARRAY).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(typed.widgets[0].mode, PersistedWidgetMode::Snapshot);
    let widget = typed
        .widgets
        .into_iter()
        .next()
        .unwrap()
        .into_widget_state(None)
        .unwrap();
    assert_eq!(widget.scale, 2.0);
}

#[test]
fn m02_v1_golden_widgets_and_snapshot_index_survive_round_trip() {
    for bytes in [EMPTY, REGION, MIXED] {
        let v1: Value = serde_json::from_slice(bytes).unwrap();
        let state = migrated(bytes);
        assert_eq!(state["widgets"], v1["widgets"]);
        assert_eq!(state["snapshots"], v1["snapshots"]);
        let (state, warnings) = PersistedState::decode_json(bytes).unwrap();
        assert!(warnings.is_empty());
        let encoded: Value = serde_json::from_slice(&state.encode_json().unwrap()).unwrap();
        assert_eq!(encoded["widgets"], v1["widgets"]);
        assert_eq!(encoded["snapshots"], v1["snapshots"]);
        assert_eq!(encoded["schema_version"], 2);
    }
}

#[test]
fn m03_v2_web_widget_and_profile_metadata_round_trip() {
    let (state, _) =
        PersistedState::decode_json(&serde_json::to_vec(&web_state()).unwrap()).unwrap();
    let bytes = state.encode_json().unwrap();
    let (decoded, warnings) = PersistedState::decode_json(&bytes).unwrap();
    assert_eq!(decoded, state);
    assert_eq!(decoded.web.profile_epoch, 8);
    assert_eq!(
        decoded.widgets[0].clone().into_widget_state(None).unwrap(),
        web_widget()
    );
    assert!(warnings.is_empty());
}

#[test]
fn m04_invalid_web_entry_is_dropped_while_v1_survives() {
    let mut state = web_state();
    state["widgets"][0]["mode"]["spec"]["url"] = json!("file:///etc/test");
    let screen: Value = serde_json::from_slice(REGION).unwrap();
    state["widgets"]
        .as_array_mut()
        .unwrap()
        .push(screen["widgets"][0].clone());
    let (fixed, report) = migrate_state(state).unwrap();
    assert_eq!(report.dropped.len(), 1);
    assert_eq!(report.dropped[0].index, 0);
    assert_eq!(report.dropped[0].id, Some(WidgetId(30)));
    assert_eq!(fixed["widgets"], screen["widgets"]);
}

#[test]
fn m05_future_versions_preserve_version_before_validating_layout() {
    assert_eq!(
        load_state(br#"{"schema_version":99,"fiction":[]}"#),
        LoadOutcome::Future { found: 99 }
    );
}

#[test]
fn m06_corrupt_json_and_invalid_envelopes_are_distinct_from_future() {
    for data in [
        b"[".as_slice(),
        br#"{"widgets":{}}"#,
        br#"{"schema_version":-1,"widgets":[]}"#,
    ] {
        assert!(matches!(load_state(data), LoadOutcome::Corrupt { .. }));
    }
}

#[test]
fn m07_migration_requests_backup_only_for_pre_v2_input() {
    let LoadOutcome::Loaded { state, report } = load_state(MIXED) else {
        panic!("expected v1 migration")
    };
    assert!(report.needs_backup);
    assert_eq!((report.from, report.to), (1, 2));
    let (second, report) = migrate_state(state.clone()).unwrap();
    assert_eq!(second, state);
    assert!(!report.needs_backup);
    assert_eq!((report.from, report.to), (2, 2));
}

#[test]
fn m08_unknown_enum_and_runtime_fields_repair_without_leaking_data() {
    let mut state = web_state();
    let entry = &mut state["widgets"][0];
    entry["input_mode"] = json!("Interactive");
    entry["health"] = json!("Ok");
    entry["mode"]["spec"]["cookies"] = json!([{"value":"test-only"}]);
    entry["mode"]["spec"]["cookie_policy"] = json!("NewPolicy");
    entry["mode"]["spec"]["strategy"] = json!("NewStrategy");
    let (fixed, report) = migrate_state(state).unwrap();
    assert_eq!(report.repaired.len(), 1);
    let entry = &fixed["widgets"][0];
    assert!(entry.get("input_mode").is_none() && entry.get("health").is_none());
    let spec = &entry["mode"]["spec"];
    assert!(spec.get("cookies").is_none());
    assert_eq!(spec["cookie_policy"], "Off");
    assert_eq!(spec["strategy"], "VisualOffset");
}

#[test]
fn m09_restore_clamps_web_frame_to_desktop_without_runtime() {
    let mut widget = web_widget();
    widget.frame = ScreenRect::new(50_000, 50_000, 800, 450);
    let c = restore(vec![widget], false);
    let restored = c.state().widgets().get(WidgetId(30)).unwrap();
    assert_eq!(restored.frame, ScreenRect::new(1760, 1150, 800, 450));
    assert_eq!(
        restored.health,
        pinlet_core::widget::SourceHealth::PausedByUser
    );
}

#[test]
fn m10_click_through_cannot_restore_into_interactive() {
    let mut state = web_state();
    state["widgets"][0]["interaction"] = json!("ClickThrough");
    state["widgets"][0]["input_mode"] = json!("Interactive");
    let (typed, _) = PersistedState::decode_json(&serde_json::to_vec(&state).unwrap()).unwrap();
    let widget = typed
        .widgets
        .into_iter()
        .next()
        .unwrap()
        .into_widget_state(None)
        .unwrap();
    assert_eq!(widget.interaction, Interaction::ClickThrough);
    let mut c = restore(vec![widget], true);
    let id = WidgetId(30);
    c.handle(AppEvent::Web(WebEvent::Created { id }));
    c.handle(AppEvent::Web(WebEvent::Mode {
        id,
        req: ModeRequest::Enter(EnterVia::Hotkey),
    }));
    assert_eq!(c.state().web.modes[&id], WebInputMode::Pin);
    assert_eq!(c.state().web.interactive, None);
}

#[test]
fn m11_restore_reseeds_ids_above_loaded_entries() {
    let mut c = restore(vec![web_widget()], false);
    c.handle(AppEvent::Hotkey(HotkeyAction::BeginSelection));
    let commands = c.handle(AppEvent::Selection(SelectionOutcome::Completed {
        monitor: MonitorId(1),
        rect: ScreenRect::new(0, 0, 80, 60),
        modifiers: Modifiers::empty(),
        window_hint: None,
    }));
    assert!(commands.iter().any(
        |cmd| matches!(cmd, AppCommand::CreateWidget { state, .. } if state.id == WidgetId(31))
    ));
}

#[test]
fn m12_migration_preserves_widget_order() {
    let (state, _) = PersistedState::decode_json(MIXED).unwrap();
    assert_eq!(
        state.widgets.iter().map(|w| w.id).collect::<Vec<_>>(),
        [WidgetId(30), WidgetId(7)]
    );
}

#[test]
fn cfg01_config_store_migrates_one_to_two_with_web_defaults() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "pinlet-m9-config-{}-{unique}.toml",
        std::process::id()
    ));
    fs::write(&path, "schema_version = 1\n[general]\nautostart = true\n").unwrap();
    let result = ConfigStore::new(path.clone()).load();
    fs::remove_file(path).unwrap();
    let (config, warning) = result.unwrap();
    assert!(config.general.autostart);
    assert_eq!(config.schema_version, CURRENT_SCHEMA);
    assert_eq!(*config.web, WebConfig::default());
    assert!(matches!(
        warning,
        Some(ConfigWarning::Migrated { from: 1, to: 2 })
    ));
}

#[test]
fn cfg02_web_settings_are_repaired_and_clamped() {
    let input: AppConfig = toml::from_str(
        r#"
[web]
max_widgets = 0
idle_teardown_ms = 70000
glow_hex = "invalid"
session_cookie_ttl_days = 800
cookie_checkpoint_min = 7200
profile_max_mb = 1
suspend_hidden_after_s = 200000
restore_mode = "future"
[web.companion]
cookie_policy = "future"
extension_ids = ["invalid", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"]
"#,
    )
    .unwrap();
    let cfg = input.validated();
    let w = &cfg.web;
    assert_eq!(w.max_widgets, 1);
    assert_eq!(w.idle_teardown_ms, 60_000);
    assert_eq!(w.glow_hex, "#00E5FF");
    assert_eq!(w.profile_max_mb, 64);
    assert_eq!(w.session_cookie_ttl_days, 365);
    assert_eq!(w.cookie_checkpoint_min, 1440);
    assert_eq!(w.suspend_hidden_after_s, 86_400);
    assert_eq!(w.restore_mode, WebRestoreMode::Immediate);
    assert_eq!(w.companion.cookie_policy, CookiePolicy::Off);
    assert_eq!(
        w.companion.extension_ids,
        ["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"]
    );
    assert_eq!(cfg.clone().validated(), cfg);
}

#[test]
fn cfg03_v2_hotkey_defaults_match_documented_toml() {
    let config: AppConfig = toml::from_str(
        r#"
schema_version = 2
[hotkeys]
toggle_web_interactive = "Ctrl+Alt+I"
begin_web_selection = "Ctrl+Alt+W"
"#,
    )
    .unwrap();
    assert_eq!(config, AppConfig::default());
    let serialized = toml::to_string_pretty(&config).unwrap();
    for expected in [
        "[web]",
        "[web.companion]",
        "cookie_policy = \"non_http_only\"",
    ] {
        assert!(serialized.contains(expected), "{expected}");
    }
    assert_eq!(toml::from_str::<AppConfig>(&serialized).unwrap(), config);
}

#[test]
fn cfg04_new_hotkeys_report_conflicts_with_v1_bindings() {
    let mut cfg = AppConfig::default();
    cfg.hotkeys.begin_web_selection = cfg.hotkeys.begin_selection;
    let spec = cfg.hotkeys.begin_selection;
    let cfg = cfg.validated();
    assert_eq!(
        cfg.hotkeys.web_conflicts(),
        vec![(HotkeyAction::BeginWebSelection, spec)]
    );
    assert_eq!(cfg.hotkeys.begin_selection, spec);
}

#[test]
fn hk01_existing_hotkey_ids_are_stable() {
    assert_eq!(
        [
            HotkeyAction::BeginSelection.id(),
            HotkeyAction::ToggleClickThroughAll.id(),
            HotkeyAction::ToggleVisibilityAll.id()
        ],
        [1, 2, 3]
    );
}

#[test]
fn hk02_web_interactive_id_and_hotkey_spelling_are_stable() {
    assert_eq!(HotkeyAction::ToggleWebInteractive.id(), 4);
    assert_eq!(
        AppConfig::default()
            .hotkeys
            .toggle_web_interactive
            .to_string(),
        "Ctrl+Alt+I"
    );
}

#[test]
fn hk03_web_selection_id_and_hotkey_spelling_are_stable() {
    assert_eq!(HotkeyAction::BeginWebSelection.id(), 5);
    assert_eq!(
        AppConfig::default().hotkeys.begin_web_selection,
        "Alt+Ctrl+W".parse::<HotkeySpec>().unwrap()
    );
}

#[test]
fn hk04_conflict_between_web_bindings_is_deterministic() {
    let mut cfg = AppConfig::default();
    let first = cfg.hotkeys.toggle_web_interactive;
    cfg.hotkeys.begin_web_selection = first;
    assert_eq!(
        cfg.hotkeys.web_conflicts(),
        vec![(HotkeyAction::BeginWebSelection, first)]
    );
}
