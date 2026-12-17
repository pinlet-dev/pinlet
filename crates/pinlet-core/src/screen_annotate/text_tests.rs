//! Unit tests for text-box annotation primitives, font-size tier mapping, drag/click box
//! resolution, and unified undo-stack integration.

use super::*;
use crate::{
    geometry::{PhysSize, ScreenRect},
    image::CpuImage,
};

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn stroke_width_maps_to_exact_text_font_size_tiers() {
    assert_eq!(StrokeWidth::Thin.font_size_px(), 18.0);
    assert_eq!(StrokeWidth::Medium.font_size_px(), 28.0);
    assert_eq!(StrokeWidth::Thick.font_size_px(), 40.0);

    let mut state = ScreenAnnotateState::new(ScreenRect::new(0, 0, 1920, 1080));
    assert_eq!(state.text_font_size(), 28.0);
    state.set_width(StrokeWidth::Thin);
    assert_eq!(state.text_font_size(), 18.0);
    state.set_width(StrokeWidth::Thick);
    assert_eq!(state.text_font_size(), 40.0);
}

#[test]
fn text_box_drag_and_light_click_resolve_in_original_image_space() {
    let mut state = ScreenAnnotateState::new(ScreenRect::new(0, 0, 1920, 1080));
    state.set_tool(AnnotationTool::Text);
    state.set_width(StrokeWidth::Medium);

    // Light click without dragging produces a default-width box anchored at click top-left.
    state.begin_annotation_screen(CanvasPoint::new(300.0, 200.0));
    assert!(state.active_text_draft().is_some());
    let click_box = state
        .finish_text_box_drag()
        .expect("light click resolves default box");
    assert!(state.active_text_draft().is_none());
    assert!(approx_eq(click_box.x, 300.0));
    assert!(approx_eq(click_box.y, 200.0));
    assert!(approx_eq(click_box.w, DEFAULT_TEXT_BOX_WIDTH_PX));
    assert!(click_box.h >= 28.0 * 1.65);

    // Reverse drag from bottom-right to top-left while zoomed 2x normalizes in original image space.
    assert!(state.zoom_at_screen(CanvasPoint::new(400.0, 300.0), 2.0));
    state.begin_annotation_screen(CanvasPoint::new(800.0, 500.0)); // image (600, 400)
    assert!(state.update_annotation_screen(CanvasPoint::new(400.0, 300.0))); // image (400, 300)
    let drag_box = state
        .finish_text_box_drag()
        .expect("dragged text box resolves");
    assert!(approx_eq(drag_box.x, 400.0));
    assert!(approx_eq(drag_box.y, 300.0));
    assert!(approx_eq(drag_box.w, 200.0));
    assert!(approx_eq(drag_box.h, 100.0));

    // Light click near right/bottom edge clamps cleanly inside desktop canvas bounds.
    let edge = resolve_text_box_rect(
        CanvasPoint::new(1900.0, 1070.0),
        CanvasRect::new(1900.0, 1070.0, 0.0, 0.0),
        1.0,
        (1920.0, 1080.0),
        StrokeWidth::Thick.font_size_px(),
    );
    assert!(edge.x >= 0.0 && edge.right() <= 1920.001);
    assert!(edge.y >= 0.0 && edge.bottom() <= 1080.001);
    assert!(edge.w >= 40.0 * 2.5 - 1e-3);
}

#[test]
fn text_note_creation_normalizes_newlines_rejects_blank_and_joins_undo_stack() {
    let mut state = ScreenAnnotateState::new(ScreenRect::new(0, 0, 1920, 1080));
    state.set_tool(AnnotationTool::Text);
    state.set_color(AnnotateColor::Cyan);
    state.set_width(StrokeWidth::Thick);
    assert!(!state.has_text_notes());

    // Blank / whitespace-only input is discarded cleanly.
    assert!(!state.commit_text_note(CanvasPoint::new(100.0, 100.0), 240.0, ""));
    assert!(!state.commit_text_note(CanvasPoint::new(100.0, 100.0), 240.0, "   \r\n\t "));
    assert!(state.items().is_empty());
    assert!(!state.has_text_notes());

    // Push a brush stroke first, then a multiline CJK text note, then an arrow.
    state.set_tool(AnnotationTool::Brush);
    state.begin_annotation_screen(CanvasPoint::new(20.0, 20.0));
    state.update_annotation_screen(CanvasPoint::new(60.0, 40.0));
    assert!(state.finish_annotation());

    state.set_tool(AnnotationTool::Text);
    state.set_color(AnnotateColor::Yellow);
    state.set_width(StrokeWidth::Thin);
    assert!(state.commit_text_note(
        CanvasPoint::new(120.0, 80.0),
        320.0,
        "第一行中文\r\nSecond line\rThird",
    ));
    assert!(state.has_text_notes());

    state.set_tool(AnnotationTool::Arrow);
    state.begin_annotation_screen(CanvasPoint::new(200.0, 200.0));
    state.update_annotation_screen(CanvasPoint::new(280.0, 240.0));
    assert!(state.finish_annotation());

    assert_eq!(state.items().len(), 3);
    match &state.items()[1] {
        AnnotationItem::TextNote(note) => {
            assert_eq!(note.origin, CanvasPoint::new(120.0, 80.0));
            assert!(approx_eq(note.box_width, 320.0));
            assert_eq!(note.text, "第一行中文\nSecond line\nThird");
            assert_eq!(note.color, AnnotateColor::Yellow);
            assert_eq!(note.font_size, 18.0);
        }
        other => panic!("expected TextNote, got {other:?}"),
    }

    // Active text draft is cancelled by undo before popping committed items.
    state.set_tool(AnnotationTool::Text);
    state.begin_annotation_screen(CanvasPoint::new(50.0, 50.0));
    assert!(state.active_text_draft().is_some());
    assert!(state.undo());
    assert!(state.active_text_draft().is_none());
    assert_eq!(state.items().len(), 3);

    // LIFO undo pops Arrow, then TextNote, leaving Brush.
    assert!(state.undo());
    assert!(state.has_text_notes());
    assert!(state.undo());
    assert!(!state.has_text_notes());
    assert_eq!(state.items().len(), 1);
    assert!(matches!(state.items()[0], AnnotationItem::Brush(_)));

    // Clear removes everything cleanly.
    assert!(state.commit_text_note(CanvasPoint::new(10.0, 10.0), 180.0, "Hello"));
    assert!(state.has_text_notes());
    assert!(state.clear());
    assert!(!state.has_text_notes());
    assert!(!state.can_undo());
}

#[test]
fn pure_core_export_handles_text_notes_without_corrupting_opaque_alpha() {
    let bounds = ScreenRect::new(0, 0, 16, 16);
    let base = CpuImage::new_zeroed(PhysSize::new(16, 16));
    let mut state = ScreenAnnotateState::new(bounds);
    assert!(state.commit_text_note(CanvasPoint::new(2.0, 2.0), 12.0, "Hi"));
    let exported = render_viewport_image(&state, &[(bounds, &base)], bounds);
    assert_eq!(exported.size, PhysSize::new(16, 16));
    assert!(exported
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .all(|px| px[3] == 255));
}

#[test]
fn text_tool_mode_hit_tests_and_moves_committed_text_notes_with_undo() {
    let mut state = ScreenAnnotateState::new(ScreenRect::new(0, 0, 1920, 1080));

    // Commit a TextNote at (100, 120) and place a Brush stroke directly across it.
    assert!(state.commit_text_note(
        CanvasPoint::new(100.0, 120.0),
        220.0,
        "Office 风格可拖动文本",
    ));
    state.set_tool(AnnotationTool::Brush);
    state.begin_annotation_screen(CanvasPoint::new(100.0, 130.0));
    state.update_annotation_screen(CanvasPoint::new(260.0, 130.0));
    assert!(state.finish_annotation());

    // Switch to Text tool: hit_test_text_note skips the newer Brush and selects TextNote (index 0).
    state.set_tool(AnnotationTool::Text);
    assert_eq!(
        state.hit_test_text_note_screen(CanvasPoint::new(140.0, 130.0), 6.0),
        Some(0)
    );
    assert_eq!(
        state.hit_test_text_note_screen(CanvasPoint::new(800.0, 600.0), 6.0),
        None
    );

    // Drag TextNote while zoomed 2x at (140, 130): +80,+40 screen px == +40,+20 image px.
    assert!(state.zoom_at_screen(CanvasPoint::new(140.0, 130.0), 2.0));
    assert_eq!(
        state.begin_move_text_note_screen(CanvasPoint::new(140.0, 130.0), 6.0),
        Some(0)
    );
    assert!(state.update_move_screen(CanvasPoint::new(220.0, 170.0)));
    assert!(state.finish_move());

    match &state.items()[0] {
        AnnotationItem::TextNote(note) => {
            assert!(approx_eq(note.origin.x, 140.0));
            assert!(approx_eq(note.origin.y, 140.0));
        }
        other => panic!("expected TextNote, got {other:?}"),
    }

    // Undo restores TextNote back to (100, 120) without deleting the Brush or TextNote.
    assert!(state.undo());
    assert_eq!(state.items().len(), 2);
    match &state.items()[0] {
        AnnotationItem::TextNote(note) => {
            assert!(approx_eq(note.origin.x, 100.0));
            assert!(approx_eq(note.origin.y, 120.0));
        }
        other => panic!("expected TextNote, got {other:?}"),
    }
}

#[test]
fn eraser_stroke_joins_undo_stack_is_immovable_and_restores_original_pixels() {
    assert_eq!(StrokeWidth::Thin.eraser_diameter_px(), 8.0);
    assert_eq!(StrokeWidth::Medium.eraser_diameter_px(), 16.0);
    assert_eq!(StrokeWidth::Thick.eraser_diameter_px(), 32.0);

    let bounds = ScreenRect::new(0, 0, 40, 40);
    let mut base = CpuImage::new_zeroed(PhysSize::new(40, 40));
    for y in 0..40 {
        for x in 0..40 {
            let off = y * base.stride + x * 4;
            let px = if (x + y) % 2 == 0 {
                [255, 0, 0, 255]
            } else {
                [0, 255, 0, 255]
            };
            base.data[off..off + 4].copy_from_slice(&px);
        }
    }

    let mut state = ScreenAnnotateState::new(bounds);
    state.set_mosaic_block_size(8);

    // 0: Mosaic covering [0..24, 0..24]
    state.set_tool(AnnotationTool::Mosaic);
    state.begin_annotation_screen(CanvasPoint::new(0.0, 0.0));
    state.update_annotation_screen(CanvasPoint::new(24.0, 24.0));
    assert!(state.finish_annotation());

    // 1: Thick red horizontal brush across y = 12
    state.set_tool(AnnotationTool::Brush);
    state.set_color(AnnotateColor::Red);
    state.set_width(StrokeWidth::Thick);
    state.begin_annotation_screen(CanvasPoint::new(2.0, 12.0));
    state.update_annotation_screen(CanvasPoint::new(36.0, 12.0));
    assert!(state.finish_annotation());
    assert!(!state.has_erasers());
    assert_eq!(state.epoch0_committed_mosaics().len(), 1);

    // 2: Thin (8px) vertical EraserStroke at x = 12, erasing both Brush and Mosaic pixels!
    state.set_tool(AnnotationTool::Eraser);
    state.set_width(StrokeWidth::Thin);
    state.begin_annotation_screen(CanvasPoint::new(12.0, 2.0));
    assert!(state.has_erasers());
    assert!(state.update_annotation_screen(CanvasPoint::new(12.0, 22.0)));
    // Mid-stroke undo cancels the active eraser without touching committed items.
    assert!(state.undo());
    assert!(!state.has_erasers());
    assert_eq!(state.items().len(), 2);

    // Commit the eraser stroke cleanly.
    state.begin_annotation_screen(CanvasPoint::new(12.0, 2.0));
    assert!(state.update_annotation_screen(CanvasPoint::new(12.0, 22.0)));
    assert!(state.finish_annotation());
    assert!(state.has_erasers());
    assert_eq!(state.items().len(), 3);
    assert!(!is_movable_item(&state.items()[2]));
    assert!(item_bounding_box(&state.items()[2]).is_none());
    assert!(!state.commit_move(2, 5.0, 5.0));

    // 3: Blue brush drawn AFTER the eraser at (12.5, 12.5) must render ON TOP of the erased area!
    state.set_tool(AnnotationTool::Brush);
    state.set_color(AnnotateColor::Blue);
    state.set_width(StrokeWidth::Medium);
    state.begin_annotation_screen(CanvasPoint::new(12.5, 12.5));
    assert!(state.finish_annotation());

    let exported = render_viewport_image(&state, &[(bounds, &base)], bounds);
    // (12, 4) was inside Mosaic, erased by EraserStroke -> restored to original checkerboard [255,0,0,255]!
    let erased_mosaic_off = 4 * exported.stride + 12 * 4;
    assert_eq!(
        &exported.data[erased_mosaic_off..erased_mosaic_off + 4],
        &[255, 0, 0, 255]
    );
    // (12, 12) had Blue brush drawn AFTER eraser -> Blue BGRA!
    let post_eraser_off = 12 * exported.stride + 12 * 4;
    assert_eq!(
        &exported.data[post_eraser_off..post_eraser_off + 4],
        &AnnotateColor::Blue.bgra8()
    );
    // (30, 12) was untouched by eraser -> still Red BGRA!
    let untouched_brush_off = 12 * exported.stride + 30 * 4;
    assert_eq!(
        &exported.data[untouched_brush_off..untouched_brush_off + 4],
        &AnnotateColor::Red.bgra8()
    );
    // (2, 2) was inside Mosaic and untouched by eraser -> averaged checkerboard [128,128,0,255]!
    let untouched_mosaic_off = 2 * exported.stride + 2 * 4;
    assert_eq!(
        &exported.data[untouched_mosaic_off..untouched_mosaic_off + 4],
        &[128, 128, 0, 255]
    );

    // Undo pops Blue brush, then pops EraserStroke -> (12, 4) becomes mosaicked again & (12, 12) Red!
    assert!(state.undo());
    assert!(state.undo());
    assert!(!state.has_erasers());
    let after_undo = render_viewport_image(&state, &[(bounds, &base)], bounds);
    assert_eq!(
        &after_undo.data[erased_mosaic_off..erased_mosaic_off + 4],
        &[128, 128, 0, 255]
    );
    assert_eq!(
        &after_undo.data[post_eraser_off..post_eraser_off + 4],
        &AnnotateColor::Red.bgra8()
    );
}

#[test]
fn move_tool_selects_text_note_clears_on_blank_and_deletes_with_undo_restore() {
    let mut state = ScreenAnnotateState::new(ScreenRect::new(0, 0, 1920, 1080));

    // 0: Brush stroke at (40, 40) -> (120, 40)
    state.set_tool(AnnotationTool::Brush);
    state.begin_annotation_screen(CanvasPoint::new(40.0, 40.0));
    state.update_annotation_screen(CanvasPoint::new(120.0, 40.0));
    assert!(state.finish_annotation());

    // 1: TextNote A at (100, 150)
    assert!(state.commit_text_note(CanvasPoint::new(100.0, 150.0), 200.0, "文本框 A"));
    // 2: TextNote B at (500, 300)
    assert!(state.commit_text_note(CanvasPoint::new(500.0, 300.0), 200.0, "文本框 B"));
    assert_eq!(state.selected_item_index(), None);

    // Switch to Move tool and single-click TextNote A: stays selected after mouse release.
    state.set_tool(AnnotationTool::Move);
    assert_eq!(
        state.begin_move_screen(CanvasPoint::new(140.0, 165.0), 8.0),
        Some(1)
    );
    assert!(!state.finish_move());
    assert_eq!(state.selected_item_index(), Some(1));
    assert_eq!(state.selected_text_note_index(), Some(1));

    // Drag TextNote A by (+20, +15) and release: stays selected at index 1.
    assert_eq!(
        state.begin_move_screen(CanvasPoint::new(140.0, 165.0), 8.0),
        Some(1)
    );
    assert!(state.update_move_screen(CanvasPoint::new(160.0, 180.0)));
    assert!(state.finish_move());
    assert_eq!(state.selected_item_index(), Some(1));
    assert_eq!(state.selected_text_note_index(), Some(1));

    // Click blank area: clears selection, and Del does nothing.
    assert_eq!(
        state.begin_move_screen(CanvasPoint::new(900.0, 700.0), 8.0),
        None
    );
    assert_eq!(state.selected_item_index(), None);
    assert_eq!(state.selected_text_note_index(), None);
    assert!(!state.delete_selected_text_box());
    assert_eq!(state.items().len(), 3);

    // Click Brush (index 0): selected_text_note_index is None, Del refuses to delete non-TextNote.
    assert_eq!(
        state.begin_move_screen(CanvasPoint::new(80.0, 40.0), 8.0),
        Some(0)
    );
    assert!(!state.finish_move());
    assert_eq!(state.selected_item_index(), Some(0));
    assert_eq!(state.selected_text_note_index(), None);
    assert!(!state.delete_selected_text_box());
    assert_eq!(state.items().len(), 3);

    // Re-select TextNote A at its moved location (120, 165) and delete via Del.
    assert_eq!(
        state.begin_move_screen(CanvasPoint::new(160.0, 180.0), 8.0),
        Some(1)
    );
    assert!(!state.finish_move());
    assert!(state.delete_selected_text_box());
    assert_eq!(state.selected_item_index(), None);
    assert_eq!(state.items().len(), 2);
    assert!(matches!(state.items()[0], AnnotationItem::Brush(_)));
    assert!(matches!(
        &state.items()[1],
        AnnotationItem::TextNote(note) if note.text == "文本框 B"
    ));
    assert!(matches!(
        state.history().last(),
        Some(HistoryAction::DeleteItem {
            index: 1,
            item: AnnotationItem::TextNote(note),
        }) if note.text == "文本框 A"
    ));

    // Ctrl+Z #1 restores TextNote A in place at index 1 (at its moved position (120, 165)).
    assert!(state.undo());
    assert_eq!(state.items().len(), 3);
    match &state.items()[1] {
        AnnotationItem::TextNote(note) => {
            assert_eq!(note.text, "文本框 A");
            assert!(approx_eq(note.origin.x, 120.0));
            assert!(approx_eq(note.origin.y, 165.0));
        }
        other => panic!("expected restored TextNote A at index 1, got {other:?}"),
    }

    // Ctrl+Z #2 reverts the earlier move of TextNote A back to (100, 150).
    assert!(state.undo());
    match &state.items()[1] {
        AnnotationItem::TextNote(note) => {
            assert!(approx_eq(note.origin.x, 100.0));
            assert!(approx_eq(note.origin.y, 150.0));
        }
        other => panic!("expected TextNote A at original origin, got {other:?}"),
    }
}

#[test]
fn selection_clears_on_tool_switch_begin_annotation_clear_and_text_draft_cancels() {
    let mut state = ScreenAnnotateState::new(ScreenRect::new(0, 0, 1920, 1080));
    assert!(state.commit_text_note(CanvasPoint::new(100.0, 100.0), 200.0, "Hello"));

    // Select in Move mode -> switching tool clears selection.
    state.set_tool(AnnotationTool::Move);
    assert_eq!(
        state.begin_move_screen(CanvasPoint::new(130.0, 115.0), 8.0),
        Some(0)
    );
    assert!(!state.finish_move());
    assert_eq!(state.selected_item_index(), Some(0));
    state.set_tool(AnnotationTool::Text);
    assert_eq!(state.selected_item_index(), None);

    // Select committed TextNote in Text mode -> starting a new text box clears selection,
    // and cancel_text_draft discards the in-progress draft with zero residual items.
    assert_eq!(
        state.begin_move_text_note_screen(CanvasPoint::new(130.0, 115.0), 8.0),
        Some(0)
    );
    assert!(!state.finish_move());
    assert_eq!(state.selected_item_index(), Some(0));
    state.begin_annotation_screen(CanvasPoint::new(400.0, 300.0));
    assert_eq!(state.selected_item_index(), None);
    assert!(state.active_text_draft().is_some());
    assert!(state.cancel_text_draft());
    assert!(state.active_text_draft().is_none());
    assert_eq!(state.items().len(), 1);

    // Clear removes items, history, and selection.
    state.set_tool(AnnotationTool::Move);
    assert_eq!(
        state.begin_move_screen(CanvasPoint::new(130.0, 115.0), 8.0),
        Some(0)
    );
    assert!(!state.finish_move());
    assert!(state.clear());
    assert_eq!(state.selected_item_index(), None);
    assert!(state.items().is_empty());
    assert!(state.history().is_empty());
}

#[test]
fn delete_text_box_interleaved_with_subsequent_move_and_undo_preserves_indices() {
    let mut state = ScreenAnnotateState::new(ScreenRect::new(0, 0, 1920, 1080));
    assert!(state.commit_text_note(CanvasPoint::new(80.0, 80.0), 180.0, "First"));
    assert!(state.commit_text_note(CanvasPoint::new(400.0, 200.0), 180.0, "Second"));

    // Select and delete index 0 ("First"): "Second" shifts to index 0.
    state.set_tool(AnnotationTool::Move);
    assert_eq!(
        state.begin_move_screen(CanvasPoint::new(100.0, 95.0), 8.0),
        Some(0)
    );
    assert!(!state.finish_move());
    assert!(state.delete_selected_text_box());
    assert_eq!(state.items().len(), 1);

    // Move "Second" (currently at index 0) by (+30, -10).
    assert!(state.commit_move(0, 30.0, -10.0));
    match &state.items()[0] {
        AnnotationItem::TextNote(note) => {
            assert_eq!(note.text, "Second");
            assert!(approx_eq(note.origin.x, 430.0));
            assert!(approx_eq(note.origin.y, 190.0));
        }
        other => panic!("expected moved Second, got {other:?}"),
    }

    // Undo #1 reverts "Second" move back to (400, 200).
    assert!(state.undo());
    // Undo #2 re-inserts "First" at index 0, restoring "Second" at index 1.
    assert!(state.undo());
    assert_eq!(state.items().len(), 2);
    match (&state.items()[0], &state.items()[1]) {
        (AnnotationItem::TextNote(first), AnnotationItem::TextNote(second)) => {
            assert_eq!(first.text, "First");
            assert!(approx_eq(first.origin.x, 80.0));
            assert!(approx_eq(first.origin.y, 80.0));
            assert_eq!(second.text, "Second");
            assert!(approx_eq(second.origin.x, 400.0));
            assert!(approx_eq(second.origin.y, 200.0));
        }
        other => panic!("expected [First, Second], got {other:?}"),
    }
}
