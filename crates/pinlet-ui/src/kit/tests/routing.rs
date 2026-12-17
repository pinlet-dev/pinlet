use super::{chord, click, key, FocusManager, Key, Modifiers, NamedKey, PointF, UiInput, UiItem};
use crate::{
    kit::{visual::mix, Button, Label, NodeId, Scroll, Toggle, UiNode},
    test_support::{PaintOp, RecordingPainter},
    Brush, Color, RectF, Theme, UiCursor,
};

#[test]
fn tab_and_shift_tab_wrap_and_skip_labels() {
    let mut router = FocusManager::default();
    let mut label = Label::new("General");
    let mut button = Button::new("Open");
    let mut toggle = Toggle::new("Launch at login", false);
    label.layout(RectF::new(0.0, 0.0, 100.0, 20.0));
    {
        let mut items = [
            UiItem::new(NodeId(1), &mut label),
            UiItem::new(NodeId(2), &mut button),
            UiItem::new(NodeId(3), &mut toggle),
        ];
        router.handle_input(&mut items, key(NamedKey::Tab), 0);
        assert_eq!(router.focused(), Some(NodeId(2)));
        router.handle_input(&mut items, key(NamedKey::Space), 30);
        router.handle_input(
            &mut items,
            chord(Key::Named(NamedKey::Tab), Modifiers::SHIFT),
            60,
        );
        assert_eq!(router.focused(), Some(NodeId(3)));
        router.handle_input(&mut items, key(NamedKey::Enter), 90);
        router.handle_input(
            &mut items,
            UiInput::KeyDown {
                key: Key::Named(NamedKey::Enter),
                modifiers: Modifiers::empty(),
                repeat: true,
            },
            100,
        );
        router.handle_input(&mut items, key(NamedKey::Tab), 110);
        assert_eq!(router.focused(), Some(NodeId(2)));
        router.handle_input(&mut items, key(NamedKey::Right), 120);
        assert_eq!(router.focused(), Some(NodeId(3)));
        router.handle_input(&mut items, key(NamedKey::Left), 130);
        assert_eq!(router.focused(), Some(NodeId(2)));
        click(&mut router, &mut items, PointF::new(5.0, 5.0), 140);
        assert_eq!(router.focused(), None);
    }
    assert!(button.take_clicked());
    assert!(!button.take_clicked());
    assert!(toggle.value());
    assert_eq!(toggle.take_change(), Some(true));
    assert_eq!(toggle.take_change(), None);
}

#[test]
fn pointer_targets_topmost_visible_item_and_cancels_an_outside_release() {
    let mut bottom = Button::new("Bottom");
    let mut top = Button::new("Top");
    let bounds = RectF::new(-20.0, 5.0, 80.0, 40.0);
    let clip = RectF::new(0.0, 5.0, 60.0, 40.0);
    bottom.layout(bounds);
    top.layout(bounds);
    let mut router = FocusManager::default();
    let mut p = RecordingPainter::default();
    {
        let mut items = [
            UiItem::new(NodeId(1), &mut bottom),
            UiItem::new(NodeId(2), &mut top).clipped_to(clip),
        ];
        let on_top = PointF::new(0.0, 12.0);
        let on_bottom = PointF::new(-1.0, 12.0);
        let response = router.handle_input(&mut items, UiInput::PointerDown(on_top), 10);
        assert_eq!(router.focused(), Some(NodeId(2)));
        assert_eq!(router.hovered(), Some(NodeId(2)));
        assert_eq!(router.pointer_capture(), Some(NodeId(2)));
        assert_eq!(response.cursor, UiCursor::Hand);
        router.handle_input(&mut items, UiInput::PointerUp(on_bottom), 15);
        assert_eq!(router.hovered(), Some(NodeId(1)));
        assert_eq!(router.pointer_capture(), None);
        router.handle_input(&mut items, UiInput::PointerDown(on_top), 20);
        router.handle_input(&mut items, UiInput::PointerCancel, 21);
        router.handle_input(&mut items, UiInput::PointerUp(on_top), 22);
        click(&mut router, &mut items, on_bottom, 25);
        let response = router.handle_input(
            &mut items,
            UiInput::PointerMove(PointF::new(60.0, 10.0)),
            30,
        );
        assert_eq!(response.cursor, UiCursor::Arrow);
        assert_eq!(router.hovered(), None);
        router.paint(&items, &mut p, &Theme::light());
    }
    assert!(bottom.take_clicked());
    assert!(!top.take_clicked());
    assert!(p.ops.contains(&PaintOp::Clip(clip, 0.0)));
    p.assert_balanced();
}

#[test]
fn focus_follows_stable_identity_when_items_move_or_disappear() {
    let mut a = Button::new("A");
    let mut b = Button::new("B");
    let mut router = FocusManager::default();
    router.handle_input(
        &mut [
            UiItem::new(NodeId(1), &mut a),
            UiItem::new(NodeId(2), &mut b),
        ],
        key(NamedKey::Tab),
        30,
    );
    router.handle_input(
        &mut [
            UiItem::new(NodeId(2), &mut b),
            UiItem::new(NodeId(1), &mut a),
        ],
        key(NamedKey::Enter),
        60,
    );
    assert!(a.take_clicked());
    assert!(!b.take_clicked());
    router.handle_input(
        &mut [UiItem::new(NodeId(2), &mut b)],
        key(NamedKey::Tab),
        90,
    );
    assert_eq!(router.focused(), Some(NodeId(2)));
    router.handle_input(&mut [], UiInput::FocusLost, 100);
    assert_eq!(router.focused(), None);
}

#[test]
fn hover_press_and_focus_tween_for_120_ms_and_stop_at_the_endpoint() {
    let theme = Theme::dark();
    let mut button = Button::new("OK");
    let bounds = RectF::new(0.0, 0.0, 100.0, 32.0);
    button.layout(bounds);
    let mut items = [UiItem::new(NodeId(1), &mut button)];
    let mut router = FocusManager::default();
    let point = PointF::new(4.0, 5.0);
    assert!(
        router
            .handle_input(&mut items, UiInput::PointerMove(point), 0)
            .redraw
    );
    assert_eq!(paint_button(&router, &items, &theme).0, theme.control);
    assert!(router.tick(60));
    let midway = mix(theme.control, theme.hover, 0.875);
    assert_eq!(paint_button(&router, &items, &theme).0, midway);
    assert!(router.is_animating());

    // Reversing mid-flight samples the previous value at that same instant.
    router.handle_input(&mut items, UiInput::PointerLeave, 60);
    assert_eq!(paint_button(&router, &items, &theme).0, midway);
    assert!(router.tick(180));
    assert_eq!(paint_button(&router, &items, &theme).0, theme.control);
    assert!(!router.is_animating());
    assert!(!router.tick(181));

    router.handle_input(&mut items, UiInput::PointerDown(point), 200);
    assert!(router.tick(260));
    let (fill, focus) = paint_button(&router, &items, &theme);
    assert_eq!(fill, mix(midway, theme.pressed, 0.875));
    assert_eq!(focus, Some(0.875));
    assert!(router.tick(320));
    assert_eq!(
        paint_button(&router, &items, &theme),
        (theme.pressed, Some(1.0))
    );
    assert!(!router.is_animating());
    router.handle_input(&mut items, UiInput::PointerUp(point), 321);
    assert!(router.tick(441));
    assert_eq!(
        paint_button(&router, &items, &theme),
        (theme.hover, Some(1.0))
    );
    router.handle_input(&mut items, key(NamedKey::Space), 450);
    assert!(router.tick(570));
    assert_eq!(paint_button(&router, &items, &theme).0, theme.pressed);
    router.handle_input(
        &mut items,
        UiInput::KeyUp {
            key: Key::Named(NamedKey::Space),
            modifiers: Modifiers::empty(),
        },
        571,
    );
    assert!(router.tick(691));
    assert_eq!(paint_button(&router, &items, &theme).0, theme.hover);
    router.handle_input(&mut items, UiInput::FocusLost, 700);
    assert!(router.tick(820));
    assert_eq!(paint_button(&router, &items, &theme), (theme.control, None));
    assert!(!router.is_animating());
}

fn paint_button(
    router: &FocusManager,
    items: &[UiItem<'_>],
    theme: &Theme,
) -> (Color, Option<f32>) {
    let mut p = RecordingPainter::default();
    router.paint(items, &mut p, theme);
    let PaintOp::Rounded(_, _, Brush::Solid(fill)) = p.ops[0] else {
        panic!("expected button surface");
    };
    let focus = p.ops.iter().find_map(|op| match op {
        PaintOp::Outline(_, _, 2.0, Brush::Solid(color)) => Some(color.a),
        _ => None,
    });
    (fill, focus)
}

#[test]
fn fractional_wheel_reaches_viewport_through_a_button_and_clamps_on_resize() {
    let mut scroll = Scroll::new(240.0);
    let mut button = Button::new("Row");
    let clip = RectF::new(0.0, 0.0, 80.0, 64.0);
    scroll.layout(clip);
    button.layout(clip);
    let mut router = FocusManager::default();
    let response = router.handle_input(
        &mut [
            UiItem::new(NodeId(1), &mut scroll),
            UiItem::new(NodeId(2), &mut button),
        ],
        UiInput::Wheel {
            position: PointF::new(16.0, 16.0),
            notches: -0.5,
        },
        10,
    );
    assert!(response.redraw);
    assert_eq!(scroll.offset(), 18.0);
    let mut p = RecordingPainter::default();
    scroll.paint_content(&mut p, |p, content| {
        assert_eq!(content, RectF::new(0.0, -18.0, 80.0, 240.0));
        p.fill_rect(content, &Brush::Solid(Color::TRANSPARENT));
    });
    assert_eq!(
        p.ops,
        [
            PaintOp::Clip(clip, 0.0),
            PaintOp::Fill(
                RectF::new(0.0, -18.0, 80.0, 240.0),
                Brush::Solid(Color::TRANSPARENT)
            ),
            PaintOp::PopClip,
        ]
    );
    p.assert_balanced();
    router.handle_input(
        &mut [UiItem::new(NodeId(1), &mut scroll)],
        key(NamedKey::Tab),
        20,
    );
    router.handle_input(
        &mut [UiItem::new(NodeId(1), &mut scroll)],
        key(NamedKey::End),
        30,
    );
    assert_eq!(scroll.offset(), 176.0);
    scroll.layout(RectF::new(0.0, 0.0, 80.0, 200.0));
    assert_eq!(scroll.offset(), 40.0);
    scroll.set_content_height(150.0);
    assert_eq!(scroll.offset(), 0.0);
    assert!(!scroll.focusable());
}
