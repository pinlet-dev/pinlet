use super::*;
use crate::{
    geometry::{PhysPoint, PhysSize, ScreenRect},
    image::CpuImage,
};

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn screen_and_image_coordinates_round_trip_across_zoom_pan_and_negative_desktop() {
    let desktop = ScreenRect::new(-1920, -100, 3840, 1180);
    let mut state = ScreenAnnotateState::new(desktop);

    let pt = CanvasPoint::new(1234.5, 567.25);
    assert_eq!(state.viewport().screen_to_image(pt), pt);
    assert_eq!(state.viewport().image_to_screen(pt), pt);

    assert!(state.zoom_at_screen(CanvasPoint::new(1000.0, 500.0), 2.5));
    state.pan_by(-200.0, 80.0);

    for sample in [
        CanvasPoint::new(0.0, 0.0),
        CanvasPoint::new(1000.0, 500.0),
        CanvasPoint::new(3840.0, 1180.0),
        CanvasPoint::new(2450.75, 812.125),
    ] {
        let img = state.viewport().screen_to_image(sample);
        let back = state.viewport().image_to_screen(img);
        assert!(approx_eq(back.x, sample.x), "{} != {}", back.x, sample.x);
        assert!(approx_eq(back.y, sample.y), "{} != {}", back.y, sample.y);
    }

    let phys = PhysPoint { x: -500, y: 200 };
    let img = state.viewport().phys_to_image(phys);
    let back_phys = state.viewport().image_to_phys(img);
    assert!((back_phys.x - phys.x).abs() <= 1);
    assert!((back_phys.y - phys.y).abs() <= 1);
}

#[test]
fn anchor_zoom_preserves_image_point_under_cursor_and_clamps_range_and_pan() {
    let desktop = ScreenRect::new(0, 0, 1920, 1080);
    let mut state = ScreenAnnotateState::new(desktop);
    let anchor = CanvasPoint::new(640.0, 360.0);

    let img_before = state.viewport().screen_to_image(anchor);
    assert!(state.zoom_at_screen(anchor, 2.0));
    assert!(approx_eq(state.viewport().zoom(), 2.0));
    let img_after = state.viewport().screen_to_image(anchor);
    assert!(approx_eq(img_before.x, img_after.x));
    assert!(approx_eq(img_before.y, img_after.y));

    let anchor2 = CanvasPoint::new(1200.0, 800.0);
    let img2_before = state.viewport().screen_to_image(anchor2);
    assert!(state.zoom_at_screen(anchor2, 2.0));
    assert!(approx_eq(state.viewport().zoom(), 4.0));
    let img2_after = state.viewport().screen_to_image(anchor2);
    assert!(approx_eq(img2_before.x, img2_after.x));
    assert!(approx_eq(img2_before.y, img2_after.y));

    assert!(state.zoom_at_screen(anchor2, 10.0));
    assert!(approx_eq(state.viewport().zoom(), MAX_ZOOM));
    assert!(!state.zoom_at_screen(anchor2, 2.0));

    state.pan_by(100_000.0, 100_000.0);
    assert_eq!(state.viewport().pan(), (0.0, 0.0));
    state.pan_by(-100_000.0, -100_000.0);
    assert!(approx_eq(
        state.viewport().pan().0,
        1920.0 * (1.0 - MAX_ZOOM)
    ));
    assert!(approx_eq(
        state.viewport().pan().1,
        1080.0 * (1.0 - MAX_ZOOM)
    ));

    assert!(state.zoom_at_screen(anchor, 0.01));
    assert!(approx_eq(state.viewport().zoom(), MIN_ZOOM));
    assert_eq!(state.viewport().pan(), (0.0, 0.0));
    assert!(!state.pan_by(50.0, -50.0));
    assert_eq!(state.viewport().pan(), (0.0, 0.0));

    assert!(!state.zoom_at_screen(anchor, 0.0));
    assert!(!state.zoom_at_screen(anchor, -2.0));
    assert!(!state.zoom_at_screen(anchor, f32::NAN));
    assert!(!state.pan_by(f32::INFINITY, 1.0));
}

#[test]
fn arrow_geometry_computes_symmetric_triangle_and_handles_degenerate_and_short_arrows() {
    // Horizontal right-pointing arrow.
    let arrow = ArrowAnnotation {
        start: CanvasPoint::new(10.0, 50.0),
        end: CanvasPoint::new(110.0, 50.0),
        color: AnnotateColor::Red,
        width: StrokeWidth::Medium,
    };
    let geom = arrow.geometry().expect("valid horizontal arrow");
    assert_eq!(geom.shaft_start, arrow.start);
    assert_eq!(geom.head[0], arrow.end);
    // Shaft ends strictly before tip and strictly after start.
    assert!(geom.shaft_end.x > arrow.start.x && geom.shaft_end.x < arrow.end.x);
    assert!(approx_eq(geom.shaft_end.y, 50.0));
    // Wings are symmetric across y = 50 and sit behind the tip.
    let [tip, left, right] = geom.head;
    assert!(left.x < tip.x && approx_eq(left.x, right.x));
    assert!(approx_eq(left.y - 50.0, -(right.y - 50.0)));
    assert!((left.y - right.y).abs() > arrow.width.px() * 2.0);

    // Diagonal arrow: wings stay equidistant from tip and symmetric around the axis.
    let diag = ArrowAnnotation {
        start: CanvasPoint::new(100.0, 100.0),
        end: CanvasPoint::new(40.0, 20.0),
        color: AnnotateColor::Blue,
        width: StrokeWidth::Thick,
    };
    let dgeom = diag.geometry().expect("valid diagonal arrow");
    let d_left = (dgeom.head[1].x - dgeom.head[0].x).hypot(dgeom.head[1].y - dgeom.head[0].y);
    let d_right = (dgeom.head[2].x - dgeom.head[0].x).hypot(dgeom.head[2].y - dgeom.head[0].y);
    assert!(approx_eq(d_left, d_right));

    // Short arrow clamps head length so base never overshoots start.
    let short = ArrowAnnotation {
        start: CanvasPoint::new(0.0, 0.0),
        end: CanvasPoint::new(6.0, 0.0),
        color: AnnotateColor::Yellow,
        width: StrokeWidth::Thick,
    };
    let sgeom = short.geometry().expect("valid short arrow");
    assert!(sgeom.head[1].x > 0.0 && sgeom.head[1].x < 6.0);
    assert!(sgeom.shaft_end.x > 0.0 && sgeom.shaft_end.x < 6.0);

    // Zero-length or NaN arrow returns None.
    let zero = ArrowAnnotation {
        start: CanvasPoint::new(20.0, 20.0),
        end: CanvasPoint::new(20.0, 20.0),
        color: AnnotateColor::Red,
        width: StrokeWidth::Thin,
    };
    assert!(zero.geometry().is_none());
    let nan = ArrowAnnotation {
        start: CanvasPoint::new(f32::NAN, 0.0),
        end: CanvasPoint::new(10.0, 10.0),
        color: AnnotateColor::Red,
        width: StrokeWidth::Thin,
    };
    assert!(nan.geometry().is_none());
}

#[test]
fn rect_and_mosaic_normalize_reverse_drag_directions_in_image_space() {
    // Direct CanvasRect normalization from bottom-right to top-left and bottom-left to top-right.
    let r1 = CanvasRect::from_points(
        CanvasPoint::new(300.0, 200.0),
        CanvasPoint::new(100.0, 50.0),
    );
    assert_eq!(r1, CanvasRect::new(100.0, 50.0, 200.0, 150.0));
    let r2 = CanvasRect::from_points(
        CanvasPoint::new(100.0, 200.0),
        CanvasPoint::new(300.0, 50.0),
    );
    assert_eq!(r2, r1);

    let mut state = ScreenAnnotateState::new(ScreenRect::new(0, 0, 1920, 1080));
    // Zoom 2x at (400, 300), then reverse-drag a Rect from bottom-right to top-left.
    state.zoom_at_screen(CanvasPoint::new(400.0, 300.0), 2.0);
    state.set_tool(AnnotationTool::Rect);
    state.set_color(AnnotateColor::Green);
    state.set_width(StrokeWidth::Thin);
    state.begin_annotation_screen(CanvasPoint::new(440.0, 360.0)); // image (420, 330)
    assert!(state.update_annotation_screen(CanvasPoint::new(400.0, 300.0))); // image (400, 300)
    assert!(state.finish_annotation());

    match &state.items()[0] {
        AnnotationItem::Rect(item) => {
            assert_eq!(item.color, AnnotateColor::Green);
            assert_eq!(item.width, StrokeWidth::Thin);
            assert!(approx_eq(item.rect.x, 400.0));
            assert!(approx_eq(item.rect.y, 300.0));
            assert!(approx_eq(item.rect.w, 20.0));
            assert!(approx_eq(item.rect.h, 30.0));
        }
        other => panic!("expected Rect, got {other:?}"),
    }

    // Reverse-drag a Mosaic from bottom-right to top-left (even crossing back past anchor).
    state.set_tool(AnnotationTool::Mosaic);
    state.begin_annotation_screen(CanvasPoint::new(440.0, 360.0));
    assert!(state.update_annotation_screen(CanvasPoint::new(480.0, 400.0)));
    assert!(state.update_annotation_screen(CanvasPoint::new(380.0, 280.0))); // image (390, 290)
    assert!(state.finish_annotation());

    match &state.items()[1] {
        AnnotationItem::Mosaic(mosaic) => {
            assert_eq!(mosaic.block_size, DEFAULT_MOSAIC_BLOCK_SIZE);
            assert!(approx_eq(mosaic.rect.x, 390.0));
            assert!(approx_eq(mosaic.rect.y, 290.0));
            assert!(approx_eq(mosaic.rect.w, 30.0));
            assert!(approx_eq(mosaic.rect.h, 40.0));
        }
        other => panic!("expected Mosaic, got {other:?}"),
    }

    // Zero-area click on Rect/Mosaic/Arrow is ignored cleanly on finish.
    state.begin_annotation_screen(CanvasPoint::new(500.0, 500.0));
    assert!(!state.finish_annotation());
    assert_eq!(state.items().len(), 2);
}

#[test]
fn color_picker_tool_activation_and_ctrl_c_routing_are_isolated() {
    let mut state = ScreenAnnotateState::new(ScreenRect::new(0, 0, 1920, 1080));

    // Default tool is Brush: color picker is inactive and Ctrl+C copies the annotated image.
    assert_eq!(state.tool(), AnnotationTool::Brush);
    assert!(!state.is_color_picker_active());
    assert_eq!(state.ctrl_c_action(), AnnotateCopyAction::CopyImage);

    // Every non-ColorPicker tool routes Ctrl+C to CopyImage and keeps color picker inactive.
    for tool in [
        AnnotationTool::Move,
        AnnotationTool::Brush,
        AnnotationTool::Arrow,
        AnnotationTool::Rect,
        AnnotationTool::Mosaic,
        AnnotationTool::Text,
        AnnotationTool::Eraser,
    ] {
        state.set_tool(tool);
        assert!(!state.is_color_picker_active(), "{tool:?}");
        assert_eq!(
            state.ctrl_c_action(),
            AnnotateCopyAction::CopyImage,
            "{tool:?}"
        );
    }

    // Switching to ColorPicker activates the picker, routes Ctrl+C to CopyColor, and does not
    // spawn drawing strokes on begin_annotation_screen.
    state.set_tool(AnnotationTool::ColorPicker);
    assert!(state.is_color_picker_active());
    assert_eq!(state.ctrl_c_action(), AnnotateCopyAction::CopyColor);
    state.begin_annotation_screen(CanvasPoint::new(120.0, 240.0));
    assert!(state.active_item().is_none());
    assert!(!state.has_items());

    // Switching back to Brush deactivates color picker immediately.
    state.set_tool(AnnotationTool::Brush);
    assert!(!state.is_color_picker_active());
    assert_eq!(state.ctrl_c_action(), AnnotateCopyAction::CopyImage);
}

#[test]
fn mixed_annotation_items_share_unified_undo_stack_and_clear() {
    let mut state = ScreenAnnotateState::new(ScreenRect::new(0, 0, 1920, 1080));
    assert_eq!(state.tool(), AnnotationTool::Brush);
    assert!(!state.is_color_picker_active());
    assert_eq!(state.color(), AnnotateColor::Red);
    assert_eq!(state.width(), StrokeWidth::Medium);
    assert_eq!(AnnotationTool::ALL.len(), 8);
    assert_eq!(AnnotationTool::ALL[7], AnnotationTool::ColorPicker);
    assert_eq!(AnnotateColor::ALL.len(), 9);
    assert_eq!(StrokeWidth::ALL.len(), 3);
    assert!(!state.can_undo());

    // 1. Brush stroke
    state.set_color(AnnotateColor::Cyan);
    state.set_width(StrokeWidth::Thick);
    state.begin_annotation_screen(CanvasPoint::new(100.0, 100.0));
    assert!(state.update_annotation_screen(CanvasPoint::new(140.0, 120.0)));
    assert!(state.finish_annotation());

    // 2. Mosaic
    state.set_tool(AnnotationTool::Mosaic);
    state.begin_annotation_screen(CanvasPoint::new(200.0, 200.0));
    assert!(state.update_annotation_screen(CanvasPoint::new(260.0, 240.0)));
    assert!(state.finish_annotation());

    // 3. Rect
    state.set_tool(AnnotationTool::Rect);
    state.set_color(AnnotateColor::Yellow);
    state.begin_annotation_screen(CanvasPoint::new(300.0, 300.0));
    assert!(state.update_annotation_screen(CanvasPoint::new(380.0, 350.0)));
    assert!(state.finish_annotation());

    // 4. Arrow
    state.set_tool(AnnotationTool::Arrow);
    state.set_color(AnnotateColor::White);
    state.set_width(StrokeWidth::Thin);
    state.begin_annotation_screen(CanvasPoint::new(400.0, 400.0));
    assert!(state.update_annotation_screen(CanvasPoint::new(480.0, 440.0)));
    assert!(state.finish_annotation());

    assert_eq!(state.items().len(), 4);
    assert!(matches!(state.items()[0], AnnotationItem::Brush(_)));
    assert!(matches!(state.items()[1], AnnotationItem::Mosaic(_)));
    assert!(matches!(state.items()[2], AnnotationItem::Rect(_)));
    assert!(matches!(state.items()[3], AnnotationItem::Arrow(_)));

    // Undo cancels an active drag first without popping committed items.
    state.begin_annotation_screen(CanvasPoint::new(50.0, 50.0));
    assert!(state.active_item().is_some());
    assert!(state.undo());
    assert!(state.active_item().is_none());
    assert_eq!(state.items().len(), 4);

    // LIFO undo pops Arrow, then Rect, then Mosaic.
    assert!(state.undo());
    assert_eq!(state.items().len(), 3);
    assert!(matches!(state.items()[2], AnnotationItem::Rect(_)));
    assert!(state.undo());
    assert_eq!(state.items().len(), 2);
    assert!(matches!(state.items()[1], AnnotationItem::Mosaic(_)));
    assert_eq!(state.committed_mosaics().len(), 1);
    assert!(state.undo());
    assert_eq!(state.items().len(), 1);
    assert!(state.committed_mosaics().is_empty());

    // Clear removes everything remaining.
    assert!(state.clear());
    assert!(!state.has_items());
    assert!(!state.undo());
    assert!(!state.clear());
}

#[test]
fn wysiwyg_export_applies_mosaic_underneath_sharp_brush_rect_and_arrow() {
    let bounds = ScreenRect::new(0, 0, 32, 32);
    let mut base = CpuImage::new_zeroed(PhysSize::new(32, 32));
    // Checkerboard of pure blue (255,0,0) and pure green (0,255,0) -> mean is (128,128,0).
    for y in 0..32 {
        for x in 0..32 {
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

    // Draw an arrow FIRST, then a mosaic covering the same area: arrow MUST still render sharply on top!
    state.set_tool(AnnotationTool::Arrow);
    state.set_color(AnnotateColor::Red);
    state.set_width(StrokeWidth::Thin);
    state.begin_annotation_screen(CanvasPoint::new(2.0, 12.0));
    state.update_annotation_screen(CanvasPoint::new(28.0, 12.0));
    state.finish_annotation();

    // Draw a rectangle border around [4, 20]..[28, 30].
    state.set_tool(AnnotationTool::Rect);
    state.set_color(AnnotateColor::White);
    state.set_width(StrokeWidth::Thin);
    state.begin_annotation_screen(CanvasPoint::new(28.0, 30.0));
    state.update_annotation_screen(CanvasPoint::new(4.0, 20.0));
    state.finish_annotation();

    // Mosaic over [0, 0]..[16, 16].
    state.set_tool(AnnotationTool::Mosaic);
    state.begin_annotation_screen(CanvasPoint::new(0.0, 0.0));
    state.update_annotation_screen(CanvasPoint::new(16.0, 16.0));
    state.finish_annotation();

    let exported = render_viewport_image(&state, &[(bounds, &base)], bounds);
    assert_eq!(exported.size, PhysSize::new(32, 32));

    // Pixel (2, 2) is inside mosaic and outside arrow/rect -> exact checkerboard block mean [128, 128, 0, 255].
    let mosaic_off = 2 * exported.stride + 2 * 4;
    assert_eq!(
        &exported.data[mosaic_off..mosaic_off + 4],
        &[128, 128, 0, 255]
    );

    // Pixel (10, 12) lies on the red arrow shaft INSIDE the mosaic area -> sharp Red BGRA, NOT mosaicked!
    let arrow_off = 12 * exported.stride + 10 * 4;
    assert_eq!(
        &exported.data[arrow_off..arrow_off + 4],
        &AnnotateColor::Red.bgra8()
    );

    // Pixel (20, 12) lies squarely inside the filled red arrowhead triangle -> sharp Red BGRA!
    let tip_off = 12 * exported.stride + 20 * 4;
    assert_eq!(
        &exported.data[tip_off..tip_off + 4],
        &AnnotateColor::Red.bgra8()
    );

    // Pixel (16, 20) lies on the white rectangle top edge -> sharp White BGRA!
    let rect_off = 20 * exported.stride + 16 * 4;
    assert_eq!(
        &exported.data[rect_off..rect_off + 4],
        &AnnotateColor::White.bgra8()
    );

    // Pixel (24, 2) is outside mosaic & vector shapes -> untouched original checkerboard pixel!
    let raw_off = 2 * exported.stride + 24 * 4;
    assert_eq!(&exported.data[raw_off..raw_off + 4], &[255, 0, 0, 255]);
}

#[test]
fn wysiwyg_export_renders_zoomed_background_and_strokes() {
    let bounds = ScreenRect::new(0, 0, 16, 16);
    let mut base = CpuImage::new_zeroed(PhysSize::new(16, 16));
    for y in 0..16 {
        for x in 0..16 {
            let off = y * base.stride + x * 4;
            if x < 8 {
                base.data[off..off + 4].copy_from_slice(&[255, 0, 0, 255]);
            } else {
                base.data[off..off + 4].copy_from_slice(&[0, 255, 0, 255]);
            }
        }
    }

    let mut state = ScreenAnnotateState::new(bounds);
    state.zoom_at_screen(CanvasPoint::new(0.0, 0.0), 2.0);
    state.set_color(AnnotateColor::Red);
    state.set_width(StrokeWidth::Thin);
    state.begin_annotation_screen(CanvasPoint::new(2.0, 8.0));
    state.update_annotation_screen(CanvasPoint::new(14.0, 8.0));
    state.finish_annotation();

    let exported = render_viewport_image(&state, &[(bounds, &base)], bounds);
    assert_eq!(exported.size, PhysSize::new(16, 16));

    let interior = &exported.data[14 * 4..15 * 4];
    assert_eq!(interior, &[255, 0, 0, 255]);
    let seam = &exported.data[15 * 4..16 * 4];
    assert_eq!(seam, &[191, 64, 0, 255]);

    let center_off = 8 * exported.stride + 8 * 4;
    assert_eq!(
        &exported.data[center_off..center_off + 4],
        &AnnotateColor::Red.bgra8()
    );
    assert!(exported
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .all(|px| px[3] == 255));
}

#[test]
fn wysiwyg_export_forces_opaque_alpha_even_when_source_has_zero_alpha() {
    let bounds = ScreenRect::new(0, 0, 8, 8);
    let mut base = CpuImage::new_zeroed(PhysSize::new(8, 8));
    for (i, px) in base.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *px = [(i * 3) as u8, (i * 5) as u8, (i * 7) as u8, 0];
    }
    let mut state = ScreenAnnotateState::new(bounds);
    state.begin_annotation_screen(CanvasPoint::new(1.0, 4.0));
    state.update_annotation_screen(CanvasPoint::new(6.0, 4.0));
    state.finish_annotation();

    let unzoomed = render_viewport_image(&state, &[(bounds, &base)], bounds);
    assert_eq!(unzoomed.size, PhysSize::new(8, 8));
    assert!(unzoomed
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .all(|px| px[3] == 255));

    state.zoom_at_screen(CanvasPoint::new(4.0, 4.0), 2.5);
    state.pan_by(-2.0, -1.0);
    let zoomed = render_viewport_image(&state, &[(bounds, &base)], bounds);
    assert_eq!(zoomed.size, PhysSize::new(8, 8));
    assert!(zoomed.data.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
}

#[test]
fn pinned_snapshot_frame_centers_and_preserves_aspect_ratio() {
    let work = ScreenRect::new(0, 0, 1920, 1040);
    let frame = place_pinned_snapshot_frame(work, PhysSize::new(1920, 1080));
    assert!(frame.w <= 1248 && frame.h <= 676);
    assert!(work.contains_rect(&frame));
    let expected_ratio = 1920.0 / 1080.0;
    let actual_ratio = frame.w as f32 / frame.h as f32;
    assert!((expected_ratio - actual_ratio).abs() < 0.02);
}
