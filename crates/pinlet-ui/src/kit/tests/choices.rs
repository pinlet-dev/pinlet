use super::{click, key, FocusManager, NamedKey, PointF, UiInput, UiItem};
use crate::{
    kit::{Button, Dropdown, List, NodeId, UiNode},
    test_support::{PaintOp, RecordingPainter},
    RectF, Theme,
};

#[test]
fn dropdown_cancels_preview_on_escape_or_tab_and_commits_on_enter() {
    let mut dropdown = Dropdown::new(labels(), Some(0));
    let mut button = Button::new("Next");
    let mut router = FocusManager::default();
    let id = NodeId(1);
    dropdown.layout(RectF::new(5.0, 10.0, 100.0, 32.0));
    for (time, key_press, open, selected, change) in [
        (0, NamedKey::Tab, false, Some(0), None),
        (1, NamedKey::Space, true, Some(0), None),
        (2, NamedKey::Down, true, Some(0), None),
        (3, NamedKey::Escape, false, Some(0), None),
        (4, NamedKey::Down, true, Some(0), None),
        (5, NamedKey::End, true, Some(0), None),
        (6, NamedKey::Enter, false, Some(7), Some(7)),
        (7, NamedKey::Enter, true, Some(7), None),
        (8, NamedKey::Enter, false, Some(7), None),
        (9, NamedKey::Space, true, Some(7), None),
        (10, NamedKey::Up, true, Some(7), None),
        (11, NamedKey::Tab, false, Some(7), None),
    ] {
        router.handle_input(
            &mut [
                UiItem::new(id, &mut dropdown),
                UiItem::new(NodeId(2), &mut button),
            ],
            key(key_press),
            time,
        );
        assert_eq!(dropdown.is_open(), open, "event {key_press:?} at {time}");
        assert_eq!(dropdown.selected(), selected);
        assert_eq!(dropdown.take_change(), change);
    }
    assert_eq!(router.focused(), Some(NodeId(2)));
}

#[test]
fn dropdown_opens_above_and_its_rows_win_paint_and_hit_order() {
    let mut dropdown = Dropdown::new(labels().into_iter().take(3).collect(), Some(0));
    let header = RectF::new(35.0, 115.0, 90.0, 32.0);
    let viewport = RectF::new(0.0, 0.0, 110.0, 155.0);
    let overlay = RectF::new(20.0, 15.0, 90.0, 96.0);
    dropdown.layout(header);
    dropdown.set_viewport(viewport);
    let mut button = Button::new("Behind menu");
    button.layout(RectF::new(24.0, 45.0, 80.0, 40.0));
    let mut router = FocusManager::default();
    let id = NodeId(1);
    let mut p = RecordingPainter::default();
    {
        let mut items = [
            UiItem::new(id, &mut dropdown).clipped_to(viewport),
            UiItem::new(NodeId(2), &mut button),
        ];
        click(&mut router, &mut items, PointF::new(50.0, 130.0), 0);
        assert_eq!(items[0].node.overlay_bounds(), Some(overlay));
        router.paint(&items, &mut p, &Theme::dark());
        assert!(p.ops.contains(&PaintOp::Clip(overlay, 0.0)));
        assert_eq!(
            p.texts().map(|(text, ..)| text).collect::<Vec<_>>(),
            [
                "Choice 0",
                "Behind menu",
                "Choice 0",
                "Choice 1",
                "Choice 2"
            ]
        );
        let first = PointF::new(40.0, 25.0);
        let second = PointF::new(40.0, 62.0);
        router.handle_input(&mut items, UiInput::PointerDown(first), 2);
        router.handle_input(&mut items, UiInput::PointerUp(second), 3);
        assert_eq!(items[0].node.overlay_bounds(), Some(overlay));
        click(&mut router, &mut items, second, 4);
    }
    assert_eq!(dropdown.take_change(), Some(1));
    assert_eq!(dropdown.selected(), Some(1));
    assert!(!dropdown.is_open());
    assert!(!button.take_clicked());
    p.assert_balanced();
}

#[test]
fn empty_dropdown_and_list_skip_focus() {
    let mut dropdown = Dropdown::new(Vec::new(), Some(8));
    let mut list = List::new(Vec::new());
    let mut router = FocusManager::default();
    let mut items = [
        UiItem::new(NodeId(1), &mut dropdown),
        UiItem::new(NodeId(2), &mut list),
    ];
    router.handle_input(&mut items, key(NamedKey::Tab), 0);
    router.handle_input(&mut items, key(NamedKey::Down), 1);
    assert_eq!(router.focused(), None);
    assert_eq!(dropdown.selected(), None);
    assert_eq!(list.take_activated(), None);
}

#[test]
fn list_reveals_keyboard_selection_and_clicks_use_the_scrolled_row() {
    let mut list = List::new(labels());
    let viewport = RectF::new(0.0, 0.0, 120.0, 64.0);
    list.layout(viewport);
    let mut router = FocusManager::default();
    let id = NodeId(1);
    router.handle_input(&mut [UiItem::new(id, &mut list)], key(NamedKey::Tab), 0);
    router.handle_input(&mut [UiItem::new(id, &mut list)], key(NamedKey::End), 1);
    assert_eq!(list.selected(), Some(7));
    let mut p = RecordingPainter::default();
    router.paint(&[UiItem::new(id, &mut list)], &mut p, &Theme::light());
    assert_eq!(
        p.texts().map(|(text, ..)| text).collect::<Vec<_>>(),
        ["Choice 6", "Choice 7"]
    );
    assert!(p.ops.contains(&PaintOp::Clip(viewport, 0.0)));
    p.assert_balanced();
    router.handle_input(&mut [UiItem::new(id, &mut list)], key(NamedKey::Space), 2);
    assert_eq!(list.take_activated(), Some(7));
    let point = PointF::new(10.0, 10.0);
    router.handle_input(
        &mut [UiItem::new(id, &mut list)],
        UiInput::Wheel {
            position: point,
            notches: 1.0,
        },
        3,
    );
    click(&mut router, &mut [UiItem::new(id, &mut list)], point, 4);
    assert_eq!(list.selected(), Some(5));
    assert_eq!(list.take_activated(), Some(5));
}

fn labels() -> Vec<String> {
    (0..8).map(|index| format!("Choice {index}")).collect()
}
