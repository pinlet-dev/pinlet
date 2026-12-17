use super::{near, FocusManager, PointF, UiItem};
use crate::{
    kit::{Axis, Button, Label, NodeId, StackLayout},
    test_support::RecordingPainter,
    theme::{radius, spacing},
    RectF, Theme,
};

#[test]
fn vertical_stack_stretches_children_and_uses_wrapped_label_height() {
    let mut p = RecordingPainter::new(1.75);
    let mut label = Label::new("abcdefghij").with_wrap(true);
    let mut button = Button::new("OK");
    let mut items = [
        UiItem::new(NodeId(1), &mut label),
        UiItem::new(NodeId(2), &mut button),
    ];
    let layout = StackLayout::new(Axis::Vertical, spacing::XS, spacing::SM);
    assert_eq!(
        layout.layout(&mut p, &mut items, PointF::new(-16.0, 20.0), 64.0),
        (64.0, 87.0)
    );
    assert_eq!(items[0].node.bounds(), RectF::new(-8.0, 28.0, 48.0, 35.0));
    assert_eq!(items[1].node.bounds(), RectF::new(-8.0, 67.0, 48.0, 32.0));
    FocusManager::default().paint(&items, &mut p, &Theme::light());
    let (text, bounds, style) = p.texts().next().unwrap();
    assert_eq!(text, "abcdefghij");
    assert_eq!(bounds, RectF::new(-8.0, 28.0, 48.0, 35.0));
    assert!(style.wrap);
}

#[test]
fn horizontal_stack_shrinks_both_children_and_preserves_gaps() {
    let mut p = RecordingPainter::default();
    let mut label = Label::new("AAAAAA");
    let mut button = Button::new("Open");
    let mut items = [
        UiItem::new(NodeId(1), &mut label),
        UiItem::new(NodeId(2), &mut button),
    ];
    let stack = StackLayout::new(Axis::Horizontal, spacing::SM, spacing::XS);
    assert_eq!(
        stack.layout(&mut p, &mut items, PointF::new(10.0, 20.0), 80.0),
        (80.0, 40.0)
    );
    let first = items[0].node.bounds();
    let second = items[1].node.bounds();
    near(first.w, 42.0 * 64.0 / 94.0);
    near(second.w, 52.0 * 64.0 / 94.0);
    near(second.x - first.right(), 8.0);
    near(second.right(), 86.0);
    assert_eq!(first.x, 14.0);
    assert_eq!((first.y, first.h), (24.0, 32.0));
    assert_eq!((first.y, first.h), (second.y, second.h));

    assert_eq!(
        stack
            .layout(&mut p, &mut items, PointF::new(0.0, 0.0), 4.0)
            .0,
        4.0
    );
    assert_eq!(items[0].node.bounds().w, 0.0);
    assert_eq!(items[1].node.bounds().w, 0.0);
    assert_eq!(
        stack.layout(&mut p, &mut [], PointF::new(0.0, 0.0), 80.0),
        (8.0, 8.0)
    );
}

#[test]
fn light_and_dark_share_the_requested_dip_scale() {
    assert_eq!(
        [
            spacing::XS,
            spacing::SM,
            spacing::MD,
            spacing::LG,
            spacing::XL
        ],
        [4.0, 8.0, 12.0, 16.0, 24.0]
    );
    assert_eq!(
        [radius::XS, radius::SM, radius::MD, radius::LG],
        [4.0, 8.0, 12.0, 16.0]
    );
    let light = Theme::light();
    let dark = Theme::dark();
    assert_ne!(light.surface, dark.surface);
    assert_ne!(light.text, dark.text);
    assert_eq!(
        (light.spacing, light.corner_radius),
        (dark.spacing, dark.corner_radius)
    );
    assert_eq!(Theme::default(), dark);
}
