//! Direct2D rendering for the static screen magnify & annotation overlay.

use pinlet_core::{
    geometry::{MonitorInfo, PhysPoint, ScreenRect},
    image::CpuImage,
    ocr::{sample_desktop_rgb, RectF as OcrRectF},
    screen_annotate::{
        compute_mosaic_tiles, ActiveMove, AnnotationItem, AnnotationTool, CanvasPoint, CanvasRect,
        EraserStroke, MosaicAnnotation, ScreenAnnotateState, Viewport,
    },
};
use pinlet_ui::{Color, Painter, PointF, RectF, TextAlign, TextStyle};
use windows::{
    core::Result,
    Win32::Graphics::Direct2D::{
        ID2D1Bitmap1, D2D1_INTERPOLATION_MODE, D2D1_INTERPOLATION_MODE_LINEAR,
        D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    },
};

use crate::gfx::{D2dPainter, WindowSurface};

use super::{
    color_picker_render::{draw_color_picker_tag, draw_ocr_highlights, draw_overlay_toast_pill},
    screen_annotate_render_overlay::{
        draw_drag_contour, draw_eraser_cursor_ring, draw_item_highlight_box, draw_live_text_editor,
        draw_zoom_pill,
    },
    screen_annotate_state::LiveTextEditorState,
};

#[derive(Copy, Clone)]
pub(super) struct SceneOverlay<'a> {
    pub hovered_item: Option<usize>,
    pub live_text: Option<&'a LiveTextEditorState>,
    pub cursor_phys: Option<PhysPoint>,
    pub ocr_highlights: &'a [OcrRectF],
    pub ocr_toast: Option<&'a str>,
    pub show_color_picker: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    surface: &mut WindowSurface,
    monitor: &MonitorInfo,
    bitmaps: &[(ScreenRect, ID2D1Bitmap1)],
    original_bitmaps: &[(ScreenRect, ID2D1Bitmap1)],
    mosaic_sources: &[(ScreenRect, &CpuImage)],
    original_sources: &[(ScreenRect, &CpuImage)],
    state: &ScreenAnnotateState,
    overlay: SceneOverlay<'_>,
) -> Result<()> {
    let mut draw = surface.begin_draw()?;
    let mut painter = draw.painter();
    draw_scene(
        &mut painter,
        monitor.bounds,
        bitmaps,
        original_bitmaps,
        mosaic_sources,
        original_sources,
        state,
        Some(overlay),
    );
    painter.finish()?;
    draw.end_draw()?;
    surface.present()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_scene(
    painter: &mut D2dPainter<'_>,
    target_bounds: ScreenRect,
    bitmaps: &[(ScreenRect, ID2D1Bitmap1)],
    original_bitmaps: &[(ScreenRect, ID2D1Bitmap1)],
    mosaic_sources: &[(ScreenRect, &CpuImage)],
    original_sources: &[(ScreenRect, &CpuImage)],
    state: &ScreenAnnotateState,
    overlay: Option<SceneOverlay<'_>>,
) {
    let scale = painter.dpi_scale();
    let vp = state.viewport();
    let desktop = vp.desktop_bounds();
    let zoom = vp.zoom();
    let (pan_x, pan_y) = vp.pan();
    let ctx = DrawCtx {
        vp,
        win_ox: (target_bounds.x - desktop.x) as f32,
        win_oy: (target_bounds.y - desktop.y) as f32,
        win_w_dip: target_bounds.w as f32 / scale,
        win_h_dip: target_bounds.h as f32 / scale,
        scale,
    };

    painter.clear(Color::from_rgb8(0x0e, 0x10, 0x15));

    let interpolation =
        if (zoom - 1.0).abs() < 1e-4 && pan_x.fract().abs() < 1e-4 && pan_y.fract().abs() < 1e-4 {
            D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
        } else {
            D2D1_INTERPOLATION_MODE_LINEAR
        };

    // Layer 1a: draw frozen desktop bitmaps (epoch-0 committed mosaics are already baked in).
    for (bounds, bitmap) in bitmaps {
        let dst = ctx.monitor_dst(*bounds);
        if ctx.is_visible(dst) {
            painter.draw_bitmap_with_interpolation(bitmap, dst, interpolation);
        }
    }

    let mut entries: Vec<(Option<usize>, &AnnotationItem)> = state
        .items()
        .iter()
        .enumerate()
        .map(|(idx, item)| (Some(idx), item))
        .collect();
    if let Some(active) = state.active_item() {
        entries.push((None, active));
    }
    let first_eraser = entries
        .iter()
        .position(|(_, item)| matches!(item, AnnotationItem::EraserStroke(_)));
    let epoch0_end = first_eraser.unwrap_or(entries.len());

    let active_mosaic = if overlay.is_some() {
        match state.active_item() {
            Some(AnnotationItem::Mosaic(m)) if !m.rect.is_empty() => Some(*m),
            _ => None,
        }
    } else {
        None
    };
    if first_eraser.is_none() {
        if let Some(mosaic) = active_mosaic {
            draw_mosaic_tiles(painter, &ctx, mosaic_sources, &mosaic);
        }
    }

    // Layer 2: epoch-0 vectors/text, then chronological erasers & post-eraser epochs.
    let active_move = state.active_move();
    let mut scratch = Vec::new();
    draw_vector_epoch(
        painter,
        &ctx,
        &entries[..epoch0_end],
        active_move,
        &mut scratch,
    );

    if let Some(start) = first_eraser {
        let mut cursor = start;
        while cursor < entries.len() {
            if let (_, AnnotationItem::EraserStroke(stroke)) = entries[cursor] {
                draw_eraser_stroke(
                    painter,
                    &ctx,
                    original_bitmaps,
                    interpolation,
                    stroke,
                    &mut scratch,
                );
                cursor += 1;
                continue;
            }
            let next_eraser = entries[cursor..]
                .iter()
                .position(|(_, item)| matches!(item, AnnotationItem::EraserStroke(_)))
                .map_or(entries.len(), |off| cursor + off);
            let epoch = &entries[cursor..next_eraser];
            for &(_, item) in epoch {
                if let AnnotationItem::Mosaic(m) = item {
                    if !m.rect.is_empty() {
                        draw_mosaic_tiles(painter, &ctx, original_sources, m);
                    }
                }
            }
            draw_vector_epoch(painter, &ctx, epoch, active_move, &mut scratch);
            cursor = next_eraser;
        }
    }

    let Some(ov) = overlay else {
        return;
    };

    // Layer 3: OCR highlights, contours, transparent text editor, move highlight, eraser ring,
    // cursor color-picker tag, zoom pill, and lightweight copy toast.
    if !ov.ocr_highlights.is_empty() {
        let rects_dip: Vec<RectF> = ov
            .ocr_highlights
            .iter()
            .map(|r| ctx.rect_dip(CanvasRect::new(r.x, r.y, r.w, r.h)))
            .filter(|r| ctx.is_visible(*r))
            .collect();
        draw_ocr_highlights(painter, &rects_dip);
    }
    if let Some(mosaic) = active_mosaic {
        draw_drag_contour(
            painter,
            ctx.rect_dip(mosaic.rect),
            Color::from_rgb8(0xff, 0xff, 0xff),
        );
    }
    if let Some(draft) = state.active_text_draft() {
        if !draft.is_empty() {
            let [r, g, b] = state.color().rgb8();
            draw_drag_contour(painter, ctx.rect_dip(draft), Color::from_rgb8(r, g, b));
        }
    }
    if let Some(live) = ov.live_text {
        draw_live_text_editor(painter, &ctx, live);
    }

    if let Some(mv) = active_move {
        draw_item_highlight_box(
            painter,
            &ctx,
            state,
            mv.index,
            CanvasPoint::new(mv.current_dx, mv.current_dy),
            true,
        );
    } else if ov.live_text.is_none() {
        let selected = state.selected_text_note_index();
        if let Some(index) = selected {
            draw_item_highlight_box(
                painter,
                &ctx,
                state,
                index,
                CanvasPoint::new(0.0, 0.0),
                true,
            );
        }
        if matches!(state.tool(), AnnotationTool::Move | AnnotationTool::Text) {
            if let Some(hover_idx) = ov.hovered_item {
                if Some(hover_idx) != selected {
                    draw_item_highlight_box(
                        painter,
                        &ctx,
                        state,
                        hover_idx,
                        CanvasPoint::new(0.0, 0.0),
                        false,
                    );
                }
            }
        }
    }

    if state.tool() == AnnotationTool::Eraser && ov.live_text.is_none() {
        if let Some(phys) = ov.cursor_phys {
            draw_eraser_cursor_ring(painter, &ctx, phys, state.width().eraser_diameter_px());
        }
    }
    if ov.show_color_picker {
        if let Some(phys) = ov.cursor_phys.filter(|p| target_bounds.contains_point(*p)) {
            let img = ctx.vp.phys_to_image(phys);
            let cx = img.x.floor() as i32;
            let cy = img.y.floor() as i32;
            draw_color_picker_tag(painter, target_bounds, phys, None, |dx, dy| {
                sample_desktop_rgb(
                    original_sources,
                    PhysPoint {
                        x: desktop.x.saturating_add(cx.saturating_add(dx)),
                        y: desktop.y.saturating_add(cy.saturating_add(dy)),
                    },
                )
            });
        }
    }
    if zoom > 1.005 {
        draw_zoom_pill(painter, ctx.win_w_dip, zoom);
    }
    if let Some(toast) = ov.ocr_toast {
        if ov
            .cursor_phys
            .is_some_and(|p| target_bounds.contains_point(p))
        {
            draw_overlay_toast_pill(painter, ctx.win_w_dip, 20.0, toast);
        }
    }
}

pub(super) struct DrawCtx<'a> {
    pub vp: &'a Viewport,
    pub win_ox: f32,
    pub win_oy: f32,
    pub win_w_dip: f32,
    pub win_h_dip: f32,
    pub scale: f32,
}

impl DrawCtx<'_> {
    pub(super) fn pt_dip(&self, img: CanvasPoint) -> PointF {
        let s = self.vp.image_to_screen(img);
        PointF::new(
            (s.x - self.win_ox) / self.scale,
            (s.y - self.win_oy) / self.scale,
        )
    }

    pub(super) fn rect_dip(&self, rect: CanvasRect) -> RectF {
        let tl = self.pt_dip(CanvasPoint::new(rect.x, rect.y));
        let br = self.pt_dip(CanvasPoint::new(rect.right(), rect.bottom()));
        RectF::new(tl.x, tl.y, (br.x - tl.x).max(0.0), (br.y - tl.y).max(0.0))
    }

    fn monitor_dst(&self, bounds: ScreenRect) -> RectF {
        let desktop = self.vp.desktop_bounds();
        let zoom = self.vp.zoom();
        let (pan_x, pan_y) = self.vp.pan();
        let mx = (bounds.x - desktop.x) as f32;
        let my = (bounds.y - desktop.y) as f32;
        RectF::new(
            ((mx * zoom + pan_x) - self.win_ox) / self.scale,
            ((my * zoom + pan_y) - self.win_oy) / self.scale,
            (bounds.w as f32 * zoom) / self.scale,
            (bounds.h as f32 * zoom) / self.scale,
        )
    }

    fn is_visible(&self, dst: RectF) -> bool {
        dst.right() > 0.0 && dst.bottom() > 0.0 && dst.x < self.win_w_dip && dst.y < self.win_h_dip
    }
}

pub(super) fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color { r, g, b, a }
}

fn draw_vector_epoch(
    painter: &mut D2dPainter<'_>,
    ctx: &DrawCtx<'_>,
    entries: &[(Option<usize>, &AnnotationItem)],
    active_move: Option<ActiveMove>,
    scratch: &mut Vec<PointF>,
) {
    for &(index, item) in entries {
        let offset = match (index, active_move) {
            (Some(idx), Some(mv)) if mv.index == idx => {
                CanvasPoint::new(mv.current_dx, mv.current_dy)
            }
            _ => CanvasPoint::new(0.0, 0.0),
        };
        draw_annotation_item(painter, ctx, item, offset, scratch);
    }
}

fn draw_annotation_item(
    painter: &mut D2dPainter<'_>,
    ctx: &DrawCtx<'_>,
    item: &AnnotationItem,
    offset: CanvasPoint,
    scratch: &mut Vec<PointF>,
) {
    let zoom = ctx.vp.zoom();
    match item {
        AnnotationItem::Brush(stroke) => {
            scratch.clear();
            scratch.extend(
                stroke
                    .points
                    .iter()
                    .map(|&p| ctx.pt_dip(CanvasPoint::new(p.x + offset.x, p.y + offset.y))),
            );
            let [r, g, b] = stroke.color.rgb8();
            painter.draw_freehand_polyline(
                scratch,
                (stroke.width.px() * zoom) / ctx.scale,
                Color::from_rgb8(r, g, b),
            );
        }
        AnnotationItem::Rect(rect_item) => {
            if rect_item.rect.is_empty() {
                return;
            }
            let shifted = CanvasRect::new(
                rect_item.rect.x + offset.x,
                rect_item.rect.y + offset.y,
                rect_item.rect.w,
                rect_item.rect.h,
            );
            let [r, g, b] = rect_item.color.rgb8();
            painter.draw_rect_outline(
                ctx.rect_dip(shifted),
                (rect_item.width.px() * zoom) / ctx.scale,
                Color::from_rgb8(r, g, b),
            );
        }
        AnnotationItem::Arrow(arrow) => {
            let Some(geom) = arrow.geometry() else {
                return;
            };
            let shift =
                |pt: CanvasPoint| ctx.pt_dip(CanvasPoint::new(pt.x + offset.x, pt.y + offset.y));
            let [r, g, b] = arrow.color.rgb8();
            painter.draw_arrow(
                shift(geom.shaft_start),
                shift(geom.shaft_end),
                [
                    shift(geom.head[0]),
                    shift(geom.head[1]),
                    shift(geom.head[2]),
                ],
                (geom.shaft_width * zoom) / ctx.scale,
                Color::from_rgb8(r, g, b),
            );
        }
        AnnotationItem::TextNote(note) => {
            if note.is_empty() {
                return;
            }
            let tl = ctx.pt_dip(CanvasPoint::new(
                note.origin.x + offset.x,
                note.origin.y + offset.y,
            ));
            let width_dip = (note.box_width * zoom) / ctx.scale;
            if width_dip <= 0.5
                || tl.x >= ctx.win_w_dip
                || tl.x + width_dip <= 0.0
                || tl.y >= ctx.win_h_dip
            {
                return;
            }
            let [r, g, b] = note.color.rgb8();
            let style = TextStyle {
                size_dip: (note.font_size * zoom) / ctx.scale,
                weight: 400,
                color: Color::from_rgb8(r, g, b),
                align: TextAlign::Left,
                wrap: true,
            };
            let (_, measured_h) = painter.measure_text(&note.text, width_dip, &style);
            let height_dip = (measured_h + style.size_dip * 0.5).max(style.size_dip * 1.5);
            if tl.y + height_dip > 0.0 {
                painter.draw_text(
                    &note.text,
                    RectF::new(tl.x, tl.y, width_dip, height_dip),
                    &style,
                );
            }
        }
        AnnotationItem::Mosaic(_) | AnnotationItem::EraserStroke(_) => {}
    }
}

fn draw_eraser_stroke(
    painter: &mut D2dPainter<'_>,
    ctx: &DrawCtx<'_>,
    original_bitmaps: &[(ScreenRect, ID2D1Bitmap1)],
    interpolation: D2D1_INTERPOLATION_MODE,
    stroke: &EraserStroke,
    scratch: &mut Vec<PointF>,
) {
    if stroke.points.is_empty() {
        return;
    }
    scratch.clear();
    scratch.extend(stroke.points.iter().map(|&img| ctx.pt_dip(img)));
    let zoom = ctx.vp.zoom();
    let width_dip = (stroke.width.eraser_diameter_px() * zoom) / ctx.scale;
    let scale_xy = zoom / ctx.scale;
    for (bounds, bitmap) in original_bitmaps {
        let dst = ctx.monitor_dst(*bounds);
        if ctx.is_visible(dst) {
            painter.draw_bitmap_polyline(
                bitmap,
                dst,
                PointF::new(dst.x, dst.y),
                scale_xy,
                interpolation,
                scratch,
                width_dip,
            );
        }
    }
}

fn draw_mosaic_tiles(
    painter: &mut D2dPainter<'_>,
    ctx: &DrawCtx<'_>,
    sources: &[(ScreenRect, &CpuImage)],
    mosaic: &MosaicAnnotation,
) {
    let tiles = compute_mosaic_tiles(ctx.vp.desktop_bounds(), sources, mosaic);
    if tiles.is_empty() {
        return;
    }
    let mut visible = Vec::with_capacity(tiles.len());
    for tile in tiles {
        let dst = ctx.rect_dip(tile.rect);
        if ctx.is_visible(dst) {
            visible.push((
                dst,
                Color::from_rgb8(tile.bgra[2], tile.bgra[1], tile.bgra[0]),
            ));
        }
    }
    painter.fill_colored_rects(&visible);
}
