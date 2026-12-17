use pinlet_core::{controller::HotkeyError, hotkey::HotkeySpec};

use super::{chord, click, key, FocusManager, Key, Modifiers, NamedKey, PointF, UiInput, UiItem};
use crate::{
    kit::{Button, HotkeyCapture, HotkeyStatus, NodeId, UiNode, VisualState},
    test_support::RecordingPainter,
    RectF, Theme,
};

#[test]
fn recording_validates_chords_and_keeps_old_binding_until_success() {
    let saved = spec("Ctrl+Alt+L");
    let candidate = spec("Ctrl+Tab");
    let mut capture = HotkeyCapture::new(saved, spec("Ctrl+Alt+P"));
    let id = NodeId(1);
    let mut router = FocusManager::default();
    router.handle_input(&mut [UiItem::new(id, &mut capture)], key(NamedKey::Tab), 0);
    router.handle_input(
        &mut [UiItem::new(id, &mut capture)],
        key(NamedKey::Enter),
        1,
    );
    assert_eq!(*capture.status(), HotkeyStatus::Recording);
    router.handle_input(
        &mut [UiItem::new(id, &mut capture)],
        chord(Key::Char('a'), Modifiers::SHIFT),
        2,
    );
    assert_eq!(*capture.status(), HotkeyStatus::Invalid);
    assert_eq!(capture.take_probe(), None);
    assert_eq!(router.focused(), Some(id));
    router.handle_input(
        &mut [UiItem::new(id, &mut capture)],
        chord(Key::Named(NamedKey::Tab), Modifiers::CTRL),
        3,
    );
    let probe = capture.take_probe().unwrap();
    assert_eq!(probe.spec, candidate);
    assert_eq!(*capture.status(), HotkeyStatus::Checking(probe));
    assert_eq!(capture.take_probe(), None);
    let mut wrong = probe;
    wrong.spec = saved;
    assert!(!capture.set_probe_result(wrong, Ok(())));
    assert_eq!(capture.value(), saved);
    assert_eq!(capture.take_change(), None);
    assert!(capture.set_probe_result(probe, Ok(())));
    assert_eq!(*capture.status(), HotkeyStatus::Available);
    assert_eq!(capture.value(), candidate);
    assert_eq!(capture.take_change(), Some(candidate));
    assert_eq!(capture.take_change(), None);
}

#[test]
fn click_enters_recording_and_escape_or_focus_loss_cancels() {
    let initial = spec("Ctrl+Alt+L");
    let mut capture = HotkeyCapture::new(initial, spec("Ctrl+Alt+P"));
    let mut button = Button::new("Next");
    capture.layout(RectF::new(10.0, 10.0, 200.0, 56.0));
    let mut router = FocusManager::default();
    let id = NodeId(1);
    let point = PointF::new(20.0, 20.0);
    click(&mut router, &mut [UiItem::new(id, &mut capture)], point, 0);
    assert_eq!(*capture.status(), HotkeyStatus::Recording);
    let mut p = RecordingPainter::default();
    capture.paint(&mut p, &Theme::dark(), VisualState::default());
    assert_eq!(p.texts().next().unwrap().0, "Press keys…");
    router.handle_input(
        &mut [UiItem::new(id, &mut capture)],
        key(NamedKey::Escape),
        2,
    );
    assert_eq!(*capture.status(), HotkeyStatus::Idle);
    assert_eq!(capture.take_probe(), None);

    click(&mut router, &mut [UiItem::new(id, &mut capture)], point, 3);
    router.handle_input(
        &mut [
            UiItem::new(NodeId(2), &mut button),
            UiItem::new(id, &mut capture),
        ],
        chord(Key::Named(NamedKey::Tab), Modifiers::SHIFT),
        5,
    );
    assert_eq!(router.focused(), Some(NodeId(2)));
    assert_eq!(*capture.status(), HotkeyStatus::Idle);
    assert_eq!(capture.value(), initial);
    assert_eq!(capture.take_change(), None);
}

#[test]
fn conflicts_are_visible_and_backspace_probes_default_before_resetting() {
    let initial = spec("Ctrl+Alt+L");
    let default = spec("Ctrl+Alt+P");
    let attempted = spec("F9");
    let mut capture = HotkeyCapture::new(initial, default);
    capture.layout(RectF::new(0.0, 0.0, 240.0, 56.0));
    capture.handle_input(key(NamedKey::Enter));
    capture.handle_input(chord(Key::F(9), Modifiers::empty()));
    let probe = capture.take_probe().unwrap();
    assert_eq!(probe.spec, attempted);
    assert!(capture.set_probe_result(probe, Err(HotkeyError::Conflict)));
    assert_eq!(*capture.status(), HotkeyStatus::Conflict(attempted));
    assert_eq!(capture.value(), initial);
    assert_eq!(capture.take_change(), None);

    for theme in [Theme::light(), Theme::dark()] {
        let mut p = RecordingPainter::default();
        capture.paint(&mut p, &theme, VisualState::default());
        let mut texts = p.texts();
        assert_eq!(texts.next().unwrap().0, "Ctrl+Alt+L");
        let (hint, _, style) = texts.next().unwrap();
        assert_eq!(hint, "F9 is in use");
        assert_eq!(style.color, theme.danger);
    }

    capture.handle_input(key(NamedKey::Space));
    capture.handle_input(key(NamedKey::Backspace));
    let probe = capture.take_probe().unwrap();
    assert_eq!(probe.spec, default);
    assert_eq!(capture.value(), initial);
    assert!(capture.set_probe_result(probe, Ok(())));
    assert_eq!(capture.value(), default);
    assert_eq!(capture.take_change(), Some(default));
    let mut p = RecordingPainter::default();
    let theme = Theme::light();
    capture.paint(&mut p, &theme, VisualState::default());
    let (hint, _, style) = p.texts().last().unwrap();
    assert_eq!(hint, "Available");
    assert_eq!(style.color, theme.success);
}

#[test]
fn canceled_results_are_ignored_and_probe_failures_never_commit() {
    let saved = spec("Ctrl+Alt+P");
    let mut capture = HotkeyCapture::new(saved, saved);
    capture.handle_input(key(NamedKey::Space));
    capture.handle_input(UiInput::KeyDown {
        key: Key::Char('x'),
        modifiers: Modifiers::CTRL,
        repeat: true,
    });
    assert_eq!(*capture.status(), HotkeyStatus::Recording);
    capture.handle_input(chord(Key::Char('x'), Modifiers::CTRL));
    let candidate = capture.take_probe().unwrap();
    assert_eq!(candidate.spec, spec("Ctrl+X"));
    capture.handle_input(key(NamedKey::Escape));
    assert!(!capture.set_probe_result(candidate, Ok(())));
    assert_eq!(capture.value(), saved);

    capture.handle_input(key(NamedKey::Enter));
    capture.handle_input(chord(Key::Char('x'), Modifiers::CTRL));
    let retry = capture.take_probe().unwrap();
    assert_eq!(retry.spec, candidate.spec);
    assert!(!capture.set_probe_result(candidate, Ok(())));
    assert_eq!(*capture.status(), HotkeyStatus::Checking(retry));
    let error = HotkeyError::Platform("probe failed".into());
    assert!(capture.set_probe_result(retry, Err(error.clone())));
    assert_eq!(
        *capture.status(),
        HotkeyStatus::ProbeFailed {
            spec: candidate.spec,
            error
        }
    );
    assert_eq!(capture.value(), saved);
    assert_eq!(capture.take_change(), None);
    assert_eq!(capture.take_probe(), None);
}

fn spec(input: &str) -> HotkeySpec {
    input.parse().unwrap()
}
