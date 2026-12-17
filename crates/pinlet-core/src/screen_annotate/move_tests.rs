//! Unit tests for Move tool hit-testing, bounding boxes, coordinate translation,
//! Mosaic skip rules, and unified `HistoryAction` undo stack.

use super::*;
use crate::geometry::ScreenRect;

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn hit_test_freehand_brush_uses_segment_distance_half_width_and_tolerance() {
    let items = vec![
        AnnotationItem::Brush(FreehandStroke {
            color: AnnotateColor::Red,
            width: StrokeWidth::Thick, // 8px -> half-width 4px
            points: vec![
                CanvasPoint::new(100.0, 100.0),
                CanvasPoint::new(200.0, 100.0),
                CanvasPoint::new(200.0, 200.0),
            ],
        }),
        AnnotationItem::Brush(FreehandStroke {
            color: AnnotateColor::Blue,
            width: StrokeWidth::Thin, // 2px -> half-width 1px
            points: vec![CanvasPoint::new(350.0, 350.0)],
        }),
    ];

    // On horizontal segment, within half_w (4) + tol (3) = 7px.
    assert_eq!(hit_test_movable_item(&items, 150.0, 106.5, 3.0), Some(0));
    // Just outside threshold (7.5px away from y = 100).
    assert_eq!(hit_test_movable_item(&items, 150.0, 107.5, 3.0), None);
    // On vertical segment.
    assert_eq!(hit_test_movable_item(&items, 206.0, 160.0, 3.0), Some(0));
    // Single-point brush hit within half_w (1) + tol (4) = 5px.
    assert_eq!(hit_test_movable_item(&items, 353.0, 353.0, 4.0), Some(1));
    assert_eq!(hit_test_movable_item(&items, 360.0, 350.0, 4.0), None);
    // Non-finite query returns None safely.
    assert_eq!(hit_test_movable_item(&items, f32::NAN, 100.0, 4.0), None);
}

#[test]
fn hit_test_arrow_covers_shaft_and_arrowhead_wings() {
    let arrow = ArrowAnnotation {
        start: CanvasPoint::new(100.0, 100.0),
        end: CanvasPoint::new(260.0, 100.0),
        color: AnnotateColor::Green,
        width: StrokeWidth::Medium, // 4px -> half-width 2px
    };
    let geom = arrow.geometry().expect("valid arrow geometry");
    let items = vec![AnnotationItem::Arrow(arrow)];

    // Shaft midpoint hit within half_w (2) + tol (4) = 6px.
    assert_eq!(hit_test_movable_item(&items, 160.0, 105.5, 4.0), Some(0));
    // Miss far from shaft.
    assert_eq!(hit_test_movable_item(&items, 160.0, 115.0, 4.0), None);
    // Arrowhead wing hit (well above shaft half-width, inside triangular head).
    let wing = geom.head[1];
    let inside_head_x = (geom.head[0].x + wing.x) * 0.5;
    let inside_head_y = (geom.head[0].y + wing.y) * 0.5;
    assert_eq!(
        hit_test_movable_item(&items, inside_head_x, inside_head_y, 0.0),
        Some(0)
    );
}

#[test]
fn hit_test_rect_checks_four_edges_only_so_hollow_interior_exposes_lower_items() {
    let items = vec![
        // Underlying brush stroke inside the rectangle interior.
        AnnotationItem::Brush(FreehandStroke {
            color: AnnotateColor::Yellow,
            width: StrokeWidth::Medium,
            points: vec![
                CanvasPoint::new(180.0, 200.0),
                CanvasPoint::new(220.0, 200.0),
            ],
        }),
        // Top-most hollow rectangle surrounding (100, 100) .. (300, 300).
        AnnotationItem::Rect(RectAnnotation {
            rect: CanvasRect::new(100.0, 100.0, 200.0, 200.0),
            color: AnnotateColor::Red,
            width: StrokeWidth::Medium, // 4px -> half-width 2px
        }),
    ];

    // All four perimeter edges hit the top-most Rect (index 1).
    assert_eq!(hit_test_movable_item(&items, 200.0, 103.0, 4.0), Some(1)); // top
    assert_eq!(hit_test_movable_item(&items, 297.0, 200.0, 4.0), Some(1)); // right
    assert_eq!(hit_test_movable_item(&items, 200.0, 304.0, 4.0), Some(1)); // bottom
    assert_eq!(hit_test_movable_item(&items, 97.0, 200.0, 4.0), Some(1)); // left

    // Hollow center misses the Rect and hits the underlying Brush stroke (index 0)!
    assert_eq!(hit_test_movable_item(&items, 200.0, 200.0, 4.0), Some(0));
    // Empty interior point away from both misses completely.
    assert_eq!(hit_test_movable_item(&items, 150.0, 150.0, 4.0), None);
}

#[test]
fn hit_test_text_note_matches_bounding_rect_and_skips_mosaic_on_top() {
    let note = TextNote::new(
        CanvasPoint::new(50.0, 60.0),
        200.0,
        "第一行说明\nSecond line",
        AnnotateColor::White,
        StrokeWidth::Medium,
    );
    let items = vec![
        AnnotationItem::TextNote(note),
        // Mosaic placed ABOVE the text note covering the exact same area.
        AnnotationItem::Mosaic(MosaicAnnotation::new(
            CanvasRect::new(40.0, 50.0, 240.0, 160.0),
            DEFAULT_MOSAIC_BLOCK_SIZE,
        )),
    ];

    assert!(is_movable_item(&items[0]));
    assert!(!is_movable_item(&items[1]));
    assert!(item_bounding_box(&items[1]).is_none());

    let text_bbox = item_bounding_box(&items[0]).expect("text bounding box");
    assert!(approx_eq(text_bbox.x, 50.0));
    assert!(approx_eq(text_bbox.y, 60.0));
    assert!(approx_eq(text_bbox.w, 200.0));
    assert!(text_bbox.h >= StrokeWidth::Medium.font_size_px() * 2.5);

    // Point inside both Mosaic and TextNote skips Mosaic and hits TextNote (index 0).
    assert_eq!(hit_test_movable_item(&items, 120.0, 95.0, 4.0), Some(0));
    // Point inside Mosaic ONLY (outside TextNote) returns None.
    assert_eq!(hit_test_movable_item(&items, 270.0, 190.0, 4.0), None);
}

#[test]
fn reverse_z_order_selects_topmost_overlapping_movable_item() {
    let items = vec![
        AnnotationItem::Arrow(ArrowAnnotation {
            start: CanvasPoint::new(100.0, 100.0),
            end: CanvasPoint::new(200.0, 100.0),
            color: AnnotateColor::Red,
            width: StrokeWidth::Medium,
        }),
        AnnotationItem::Brush(FreehandStroke {
            color: AnnotateColor::Cyan,
            width: StrokeWidth::Medium,
            points: vec![
                CanvasPoint::new(150.0, 50.0),
                CanvasPoint::new(150.0, 150.0),
            ],
        }),
    ];

    // At intersection (150, 100), newer Brush (index 1) wins over older Arrow (index 0).
    assert_eq!(hit_test_movable_item(&items, 150.0, 100.0, 4.0), Some(1));
    // Away from vertical brush, older Arrow (index 0) is hit.
    assert_eq!(hit_test_movable_item(&items, 115.0, 100.0, 4.0), Some(0));
}

#[test]
fn item_bounding_box_and_translate_item_work_for_all_movable_types_and_ignore_mosaic() {
    let mut brush = AnnotationItem::Brush(FreehandStroke {
        color: AnnotateColor::Red,
        width: StrokeWidth::Medium, // 4px
        points: vec![CanvasPoint::new(10.0, 20.0), CanvasPoint::new(50.0, 80.0)],
    });
    let bbox = item_bounding_box(&brush).expect("brush bbox");
    assert_eq!(bbox, CanvasRect::new(8.0, 18.0, 44.0, 64.0));
    translate_item(&mut brush, 15.0, -5.0);
    let moved_bbox = item_bounding_box(&brush).expect("moved brush bbox");
    assert_eq!(moved_bbox, CanvasRect::new(23.0, 13.0, 44.0, 64.0));

    let mut arrow = AnnotationItem::Arrow(ArrowAnnotation {
        start: CanvasPoint::new(10.0, 50.0),
        end: CanvasPoint::new(110.0, 50.0),
        color: AnnotateColor::Blue,
        width: StrokeWidth::Thick,
    });
    let arrow_box_before = item_bounding_box(&arrow).expect("arrow bbox");
    assert!(arrow_box_before.x <= 10.0 && arrow_box_before.right() >= 110.0);
    assert!(arrow_box_before.h > StrokeWidth::Thick.px() * 2.0);
    translate_item(&mut arrow, -20.0, 30.0);
    let arrow_box_after = item_bounding_box(&arrow).expect("moved arrow bbox");
    assert!(approx_eq(arrow_box_after.x, arrow_box_before.x - 20.0));
    assert!(approx_eq(arrow_box_after.y, arrow_box_before.y + 30.0));
    assert!(approx_eq(arrow_box_after.w, arrow_box_before.w));
    assert!(approx_eq(arrow_box_after.h, arrow_box_before.h));

    let mut rect = AnnotationItem::Rect(RectAnnotation {
        rect: CanvasRect::new(100.0, 200.0, 80.0, 40.0),
        color: AnnotateColor::Green,
        width: StrokeWidth::Thin, // 2px
    });
    assert_eq!(
        item_bounding_box(&rect),
        Some(CanvasRect::new(99.0, 199.0, 82.0, 42.0))
    );
    translate_item(&mut rect, 25.0, 10.0);
    assert_eq!(
        item_bounding_box(&rect),
        Some(CanvasRect::new(124.0, 209.0, 82.0, 42.0))
    );

    let mut text = AnnotationItem::TextNote(TextNote::new(
        CanvasPoint::new(40.0, 50.0),
        180.0,
        "Hello",
        AnnotateColor::Black,
        StrokeWidth::Thin,
    ));
    translate_item(&mut text, -10.0, 22.0);
    match &text {
        AnnotationItem::TextNote(n) => {
            assert_eq!(n.origin, CanvasPoint::new(30.0, 72.0));
        }
        other => panic!("expected TextNote, got {other:?}"),
    }

    let mut mosaic = AnnotationItem::Mosaic(MosaicAnnotation::new(
        CanvasRect::new(10.0, 10.0, 50.0, 50.0),
        14,
    ));
    let original_mosaic = mosaic.clone();
    translate_item(&mut mosaic, 99.0, -42.0);
    assert_eq!(mosaic, original_mosaic);
}

#[test]
fn move_drag_and_interleaved_undo_history_restore_exact_positions_under_zoom() {
    let mut state = ScreenAnnotateState::new(ScreenRect::new(0, 0, 1920, 1080));

    // 0: Brush stroke at (100, 100) -> (200, 100)
    state.set_tool(AnnotationTool::Brush);
    state.begin_annotation_screen(CanvasPoint::new(100.0, 100.0));
    state.update_annotation_screen(CanvasPoint::new(200.0, 100.0));
    assert!(state.finish_annotation());

    // 1: Mosaic over (90, 90) .. (220, 120) — must stay immovable.
    state.set_tool(AnnotationTool::Mosaic);
    state.begin_annotation_screen(CanvasPoint::new(90.0, 90.0));
    state.update_annotation_screen(CanvasPoint::new(220.0, 120.0));
    assert!(state.finish_annotation());

    // 2: Rect at (300, 300) .. (400, 400)
    state.set_tool(AnnotationTool::Rect);
    state.begin_annotation_screen(CanvasPoint::new(300.0, 300.0));
    state.update_annotation_screen(CanvasPoint::new(400.0, 400.0));
    assert!(state.finish_annotation());

    assert_eq!(state.history().len(), 3);
    assert!(!state.commit_move(1, 20.0, 20.0)); // Mosaic rejected.

    // Switch to Move tool, zoom 2x at (150, 100), and drag Brush (0) by (+40, +20) screen px
    // == (+20, +10) original image px.
    state.set_tool(AnnotationTool::Move);
    assert!(state.zoom_at_screen(CanvasPoint::new(150.0, 100.0), 2.0));

    // Clicking without moving does not push a no-op MoveItem.
    assert_eq!(
        state.begin_move_screen(CanvasPoint::new(150.0, 100.0), 8.0),
        Some(0)
    );
    assert!(!state.finish_move());
    assert_eq!(state.history().len(), 3);

    // Dragging updates active_move preview without mutating items until finish_move.
    assert_eq!(
        state.begin_move_screen(CanvasPoint::new(150.0, 100.0), 8.0),
        Some(0)
    );
    assert!(state.update_move_screen(CanvasPoint::new(190.0, 120.0)));
    let active = state.active_move().expect("active move preview");
    assert_eq!(active.index, 0);
    assert!(approx_eq(active.current_dx, 20.0));
    assert!(approx_eq(active.current_dy, 10.0));

    // Ctrl+Z mid-drag cancels the live move without touching items or history.
    assert!(state.undo());
    assert!(state.active_move().is_none());
    assert_eq!(state.history().len(), 3);
    match &state.items()[0] {
        AnnotationItem::Brush(stroke) => {
            assert_eq!(stroke.points[0], CanvasPoint::new(100.0, 100.0))
        }
        other => panic!("expected Brush, got {other:?}"),
    }

    // Now perform and commit the move.
    assert_eq!(
        state.begin_move_screen(CanvasPoint::new(150.0, 100.0), 8.0),
        Some(0)
    );
    assert!(state.update_move_screen(CanvasPoint::new(190.0, 120.0)));
    assert!(state.finish_move());
    assert!(state.active_move().is_none());
    assert_eq!(state.history().len(), 4);
    assert!(matches!(
        state.history()[3],
        HistoryAction::MoveItem { index: 0, dx, dy } if approx_eq(dx, 20.0) && approx_eq(dy, 10.0)
    ));
    match &state.items()[0] {
        AnnotationItem::Brush(stroke) => {
            assert!(approx_eq(stroke.points[0].x, 120.0));
            assert!(approx_eq(stroke.points[0].y, 110.0));
            assert!(approx_eq(stroke.points[1].x, 220.0));
            assert!(approx_eq(stroke.points[1].y, 110.0));
        }
        other => panic!("expected Brush, got {other:?}"),
    }

    // Add a TextNote (index 3) and move it by (-15, 25).
    assert!(state.commit_text_note(CanvasPoint::new(500.0, 200.0), 160.0, "Label"));
    assert!(state.commit_move(3, -15.0, 25.0));
    assert_eq!(state.history().len(), 6);

    // Undo #1: reverts MoveItem on TextNote (3), keeping 4 items.
    assert!(state.undo());
    assert_eq!(state.items().len(), 4);
    match &state.items()[3] {
        AnnotationItem::TextNote(note) => {
            assert!(approx_eq(note.origin.x, 500.0));
            assert!(approx_eq(note.origin.y, 200.0));
        }
        other => panic!("expected TextNote, got {other:?}"),
    }

    // Undo #2: pops TextNote (3).
    assert!(state.undo());
    assert_eq!(state.items().len(), 3);

    // Undo #3: reverts MoveItem on Brush (0) back to (100, 100) -> (200, 100).
    assert!(state.undo());
    assert_eq!(state.items().len(), 3);
    match &state.items()[0] {
        AnnotationItem::Brush(stroke) => {
            assert!(approx_eq(stroke.points[0].x, 100.0));
            assert!(approx_eq(stroke.points[0].y, 100.0));
            assert!(approx_eq(stroke.points[1].x, 200.0));
            assert!(approx_eq(stroke.points[1].y, 100.0));
        }
        other => panic!("expected Brush, got {other:?}"),
    }

    // Undo #4, #5, #6 pop Rect, Mosaic, Brush cleanly.
    assert!(state.undo());
    assert!(state.undo());
    assert!(state.undo());
    assert!(state.items().is_empty());
    assert!(state.history().is_empty());
    assert!(!state.undo());
}
