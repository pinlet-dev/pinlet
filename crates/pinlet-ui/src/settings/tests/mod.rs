mod config;
mod hotkeys;
mod tooltips;

use pinlet_core::{config::AppConfig, controller::PlatformCapabilities, widget::WidgetState};

use super::{SettingsChange, SettingsUi, TitleBarHit, WindowLayout};
use crate::{
    input::{Key, Modifiers, NamedKey},
    test_support::{PaintOp, RecordingPainter},
    PointF, RectF, Theme, UiCursor, UiInput, UiResponse,
};

const SIZE: (f32, f32) = (640.0, 460.0);

fn new_ui(config: AppConfig, widgets: Vec<WidgetState>) -> SettingsUi {
    SettingsUi::new(
        config,
        widgets,
        Theme::dark(),
        &PlatformCapabilities::default(),
    )
}

fn paint(ui: &mut SettingsUi) -> RecordingPainter {
    let mut p = RecordingPainter::default();
    ui.paint(&mut p, SIZE);
    p.assert_balanced();
    p
}

fn input(ui: &mut SettingsUi, input: UiInput) -> UiResponse {
    ui.handle_input(input, SIZE)
}

fn key(ui: &mut SettingsUi, key: NamedKey) -> UiResponse {
    input(
        ui,
        UiInput::KeyDown {
            key: Key::Named(key),
            modifiers: Modifiers::empty(),
            repeat: false,
        },
    )
}

fn text_bounds(ui: &mut SettingsUi, text: &str, occurrence: usize) -> RectF {
    let p = paint(ui);
    let (_, bounds, _) = p
        .texts()
        .filter(|(value, ..)| *value == text)
        .nth(occurrence)
        .unwrap_or_else(|| panic!("missing {text:?} at index {occurrence}"));
    bounds
}

fn center(bounds: RectF) -> PointF {
    PointF::new(bounds.x + bounds.w / 2.0, bounds.y + bounds.h / 2.0)
}

fn click(ui: &mut SettingsUi, point: PointF) -> UiResponse {
    input(ui, UiInput::PointerDown(point));
    input(ui, UiInput::PointerUp(point))
}

fn click_text(ui: &mut SettingsUi, text: &str, occurrence: usize) -> UiResponse {
    let bounds = text_bounds(ui, text, occurrence);
    click(ui, center(bounds))
}

fn navigate(ui: &mut SettingsUi, label: &str) {
    let bounds = paint(ui)
        .texts()
        .filter(|(text, ..)| *text == label)
        .last()
        .unwrap()
        .1;
    assert!(click(ui, center(bounds)).redraw);
}

fn take_config(ui: &mut SettingsUi) -> AppConfig {
    let changes: [SettingsChange; 1] = ui
        .take_changes()
        .try_into()
        .expect("one configuration change");
    let [SettingsChange::Config(config)] = changes else {
        panic!("expected a configuration change");
    };
    *config
}

fn contains(p: &RecordingPainter, text: &str) -> bool {
    p.texts().any(|(value, ..)| value == text)
}

#[test]
fn four_tabs_render_their_own_content_and_navigation_never_changes_config() {
    let mut ui = new_ui(AppConfig::default(), Vec::new());
    assert!(contains(&paint(&mut ui), "Launch at login"));
    key(&mut ui, NamedKey::Tab);
    key(&mut ui, NamedKey::Tab);
    assert!(key(&mut ui, NamedKey::Enter).redraw);
    assert!(contains(&paint(&mut ui), "Regular screenshot"));
    for (tab, field) in [
        ("Save & Recording", "Recording frame rate"),
        ("About", "No network access, no telemetry."),
        ("General", "Launch at login"),
    ] {
        navigate(&mut ui, tab);
        let p = paint(&mut ui);
        assert!(contains(&p, tab));
        assert!(contains(&p, field));
        if tab == "About" {
            assert!(contains(&p, concat!("Pinlet ", env!("CARGO_PKG_VERSION"))));
            assert!(contains(&p, "MIT OR Apache-2.0"));
            assert!(contains(&p, "Source repository"));
        }
        assert!(ui.take_changes().is_empty());
    }
}

#[test]
fn title_bar_reserves_44_dips_and_reports_close_with_a_separate_intent() {
    let mut ui = new_ui(AppConfig::default(), Vec::new());
    assert_eq!(
        ui.title_bar_hit_test(PointF::new(30.0, 43.0), SIZE),
        Some(TitleBarHit::Drag)
    );
    assert_eq!(ui.title_bar_hit_test(PointF::new(30.0, 44.0), SIZE), None);
    assert_eq!(
        ui.title_bar_hit_test(PointF::new(618.0, 22.0), SIZE),
        Some(TitleBarHit::Close)
    );
    assert_eq!(ui.title_bar_hit_test(PointF::new(-1.0, 14.0), SIZE), None);
    assert!(click_text(&mut ui, "×", 0).redraw);
    assert!(ui.take_close_requested());
    assert!(!ui.take_close_requested());
    assert!(ui.take_changes().is_empty());
}

#[test]
fn backdrop_capability_and_hairline_are_supplied_as_painter_operations() {
    let theme = Theme::light();
    for (blur, alpha) in [(true, 0.55), (false, 0.96)] {
        let caps = PlatformCapabilities {
            system_backdrop_blur: blur,
            ..PlatformCapabilities::default()
        };
        let mut ui = SettingsUi::new(AppConfig::default(), Vec::new(), theme, &caps);
        let mut p = RecordingPainter::new(2.0);
        ui.paint(&mut p, SIZE);
        let PaintOp::Rounded(window, 8.0, crate::Brush::Solid(color)) = p.ops[1] else {
            panic!("expected the settings window surface");
        };
        assert_eq!(window, RectF::new(0.0, 0.0, SIZE.0, SIZE.1));
        assert_eq!(color, theme.surface.with_opacity(alpha));
        assert_eq!(matches!(p.ops[2], PaintOp::Outline(_, 8.0, 0.5, _)), !blur);
        p.assert_balanced();
    }
}

#[test]
fn about_page_displays_repository_with_hand_cursor_and_click_intent() {
    const EXPECTED_REPO: &str = "https://github.com/pinlet-dev/pinlet";
    let mut ui = new_ui(AppConfig::default(), Vec::new());
    navigate(&mut ui, "About");
    let p = paint(&mut ui);
    assert!(contains(&p, "Pinlet 1.0.1"));
    assert!(contains(&p, EXPECTED_REPO));
    assert!(contains(&p, "Open repository"));

    let url_bounds = text_bounds(&mut ui, EXPECTED_REPO, 0);
    let hover_url = input(&mut ui, UiInput::PointerMove(center(url_bounds)));
    assert_eq!(hover_url.cursor, UiCursor::Hand);
    click(&mut ui, center(url_bounds));
    assert_eq!(ui.take_repository_link(), Some(EXPECTED_REPO));
    assert_eq!(ui.take_repository_link(), None);

    let button_bounds = text_bounds(&mut ui, "Open repository", 0);
    let hover_button = input(&mut ui, UiInput::PointerMove(center(button_bounds)));
    assert_eq!(hover_button.cursor, UiCursor::Hand);
    click(&mut ui, center(button_bounds));
    assert_eq!(ui.take_repository_link(), Some(EXPECTED_REPO));
    assert_eq!(ui.take_repository_link(), None);
}

#[test]
fn host_clock_can_drive_animation_until_the_final_frame() {
    let mut ui = new_ui(AppConfig::default(), Vec::new());
    let button = text_bounds(&mut ui, "Launch at login", 0);
    assert!(input(&mut ui, UiInput::PointerMove(center(button))).redraw);
    assert!(ui.is_animating());
    assert!(ui.tick(60));
    assert!(ui.is_animating());
    assert!(ui.tick(120));
    assert!(!ui.is_animating());
    assert!(!ui.tick(121));
}
