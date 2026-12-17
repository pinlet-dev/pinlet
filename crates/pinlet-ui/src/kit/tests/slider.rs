use super::{key, FocusManager, NamedKey, PointF, UiInput, UiItem};
use crate::{
    kit::{NodeId, Slider, UiNode, VisualState},
    test_support::{PaintOp, RecordingPainter},
    Brush, RectF, Theme, UiCursor,
};

#[test]
fn slider_maps_pointer_to_the_drawn_track_with_snapped_values_and_exact_ends() {
    let mut slider = Slider::new(0.0..=10.0, 3.0, 5.0);
    slider.layout(RectF::new(-40.0, 0.0, 116.0, 32.0));
    assert_eq!(slider.value(), 6.0);
    assert_eq!(slider.value_at(-33.0), 0.0);
    assert_eq!(slider.value_at(-32.0), 0.0);
    assert_eq!(slider.value_at(-12.0), 3.0);
    assert_eq!(slider.value_at(18.0), 6.0);
    assert_eq!(slider.value_at(67.0), 9.0);
    assert_eq!(slider.value_at(68.0), 10.0);
    assert_eq!(slider.value_at(99.0), 10.0);
    assert_eq!(slider.value_at(f32::NAN), 6.0);
    let mut p = RecordingPainter::default();
    let theme = Theme::light();
    slider.paint(&mut p, &theme, VisualState::default());
    assert!(p.ops.iter().any(|op| matches!(op,
        PaintOp::Rounded(rect, 2.0, Brush::Solid(color))
            if rect.x == -32.0 && rect.y == 14.0 && rect.h == 4.0
                && (rect.w - 60.0).abs() < 0.000_1 && *color == theme.accent
    )));
    assert!(p.ops.iter().any(|op| matches!(op,
        PaintOp::Ellipse(center, 6.0, 6.0, _) if (center.x - 28.0).abs() < 0.000_1 && center.y == 16.0
    )));
}

#[test]
fn keyboard_moves_across_a_partial_last_step_and_keeps_focus_at_the_bounds() {
    let mut slider = Slider::new(0.0..=10.0, 3.0, 0.0);
    let mut router = FocusManager::default();
    let id = NodeId(1);
    router.handle_input(&mut [UiItem::new(id, &mut slider)], key(NamedKey::Tab), 0);
    for (time, direction, value, changed) in [
        (1, NamedKey::End, 10.0, Some(10.0)),
        (2, NamedKey::Up, 10.0, None),
        (3, NamedKey::Left, 9.0, Some(9.0)),
        (4, NamedKey::Down, 6.0, Some(6.0)),
        (5, NamedKey::Right, 9.0, Some(9.0)),
        (6, NamedKey::Right, 10.0, Some(10.0)),
        (7, NamedKey::Home, 0.0, Some(0.0)),
        (8, NamedKey::Left, 0.0, None),
    ] {
        router.handle_input(&mut [UiItem::new(id, &mut slider)], key(direction), time);
        assert_eq!(slider.value(), value);
        assert_eq!(slider.take_change(), changed);
        assert_eq!(router.focused(), Some(id));
    }

    let mut fractional = Slider::new(0.2..=1.0, 0.05, 1.0);
    fractional.handle_input(key(NamedKey::Left));
    assert_eq!(fractional.value(), 0.95);
}

#[test]
fn drag_stays_captured_outside_and_releasing_or_canceling_ends_it() {
    let mut slider = Slider::new(0.0..=100.0, 1.0, 50.0);
    slider.layout(RectF::new(0.0, 0.0, 116.0, 32.0));
    let mut router = FocusManager::default();
    let id = NodeId(1);
    let actions = [
        (
            UiInput::PointerDown(PointF::new(58.0, 10.0)),
            50.0,
            Some(id),
        ),
        (
            UiInput::PointerMove(PointF::new(200.0, 60.0)),
            100.0,
            Some(id),
        ),
        (UiInput::PointerUp(PointF::new(-6.0, 60.0)), 0.0, None),
        (UiInput::PointerMove(PointF::new(100.0, 10.0)), 0.0, None),
        (
            UiInput::PointerDown(PointF::new(38.0, 10.0)),
            30.0,
            Some(id),
        ),
        (UiInput::PointerCancel, 30.0, None),
        (UiInput::PointerUp(PointF::new(103.0, 10.0)), 30.0, None),
    ];
    for (ix, (event, value, capture)) in actions.into_iter().enumerate() {
        let response = router.handle_input(&mut [UiItem::new(id, &mut slider)], event, ix as u64);
        if ix < 2 {
            assert_eq!(response.cursor, UiCursor::ResizeHorizontal);
        }
        assert_eq!(router.pointer_capture(), capture);
        assert_eq!(slider.value(), value);
    }
}

#[test]
fn degenerate_sliders_have_a_finite_value_and_zero_width_preserves_it() {
    let unusable = Slider::new(f32::NEG_INFINITY..=1.0, 0.0, f32::NAN);
    assert!(!unusable.focusable());
    assert_eq!(unusable.value(), 0.0);
    let mut narrow = Slider::new(0.0..=1.0, 0.0, 0.5);
    narrow.layout(RectF::new(-5.0, 0.0, 10.0, 20.0));
    assert_eq!(narrow.value_at(-6.0), 0.5);
    assert_eq!(narrow.value_at(6.0), 0.5);
}
