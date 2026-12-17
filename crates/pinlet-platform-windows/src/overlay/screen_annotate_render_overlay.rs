//! Interactive Direct2D overlay chrome for static screen magnification and annotation
//! (live transparent text editor, selection/hover dashed boxes, drag contours, eraser ring, zoom pill).

use pinlet_core::{
    geometry::PhysPoint,
    screen_annotate::{item_bounding_box, CanvasPoint, CanvasRect, ScreenAnnotateState},
};
use pinlet_ui::{Brush, Color, Painter, PointF, RectF, TextAlign, TextStyle};

use crate::gfx::D2dPainter;

use super::{
    screen_annotate_render::{rgba, DrawCtx},
    screen_annotate_state::{LiveTextEditorState, BORDER_OUTSET_PX},
};

pub(super) fn draw_item_highlight_box(
    painter: &mut D2dPainter<'_>,
    ctx: &DrawCtx<'_>,
    state: &ScreenAnnotateState,
    index: usize,
    offset: CanvasPoint,
    emphasized: bool,
) {
    if let Some(bbox) = state.items().get(index).and_then(item_bounding_box) {
        let shifted = CanvasRect::new(bbox.x + offset.x, bbox.y + offset.y, bbox.w, bbox.h);
        draw_move_highlight_box(painter, ctx.rect_dip(shifted), emphasized);
    }
}

pub(super) fn draw_live_text_editor(
    painter: &mut D2dPainter<'_>,
    ctx: &DrawCtx<'_>,
    live: &LiveTextEditorState,
) {
    let zoom = ctx.vp.zoom();
    let tl = ctx.pt_dip(live.origin_img);
    let width_dip = ((live.box_width_img * zoom) / ctx.scale).max(1.0);
    let min_h_dip = ((live.box_height_img * zoom) / ctx.scale).max(1.0);
    let [r, g, b] = live.color.rgb8();
    let ink = Color::from_rgb8(r, g, b);
    let style = TextStyle {
        size_dip: (live.font_size_img * zoom) / ctx.scale,
        weight: 400,
        color: ink,
        align: TextAlign::Left,
        wrap: true,
    };
    let metrics = painter.measure_live_text_caret(
        &live.text,
        width_dip,
        &style,
        live.sel_start_utf16,
        live.sel_end_utf16,
    );
    let content_h = min_h_dip.max(metrics.text_height + style.size_dip * 0.35);

    let sel_brush = Brush::Solid(rgba(0.23, 0.51, 0.96, 0.35));
    for sel in &metrics.selection_rects {
        painter.fill_rect(
            RectF::new(tl.x + sel.x, tl.y + sel.y, sel.w, sel.h),
            &sel_brush,
        );
    }
    if !live.text.is_empty() {
        painter.draw_text(
            &live.text,
            RectF::new(tl.x, tl.y, width_dip, content_h + style.size_dip),
            &style,
        );
    }
    if live.caret_visible {
        let cx = tl.x + metrics.caret_x;
        let cy = tl.y + metrics.caret_y;
        painter.stroke_line(
            PointF::new(cx, cy),
            PointF::new(cx, cy + metrics.caret_height),
            (2.0 / ctx.scale).max(1.5),
            &Brush::Solid(ink),
        );
    }
    let pad_dip = BORDER_OUTSET_PX / ctx.scale;
    draw_drag_contour(
        painter,
        RectF::new(
            tl.x - pad_dip,
            tl.y - pad_dip,
            width_dip + pad_dip * 2.0,
            content_h + pad_dip * 2.0,
        ),
        ink,
    );
}

pub(super) fn draw_eraser_cursor_ring(
    painter: &mut D2dPainter<'_>,
    ctx: &DrawCtx<'_>,
    cursor_phys: PhysPoint,
    diameter_img: f32,
) {
    let screen = ctx.vp.phys_to_screen(cursor_phys);
    let center = PointF::new(
        (screen.x - ctx.win_ox) / ctx.scale,
        (screen.y - ctx.win_oy) / ctx.scale,
    );
    let r = ((diameter_img * ctx.vp.zoom()) * 0.5 / ctx.scale).max(2.0);
    if center.x + r < 0.0
        || center.y + r < 0.0
        || center.x - r > ctx.win_w_dip
        || center.y - r > ctx.win_h_dip
    {
        return;
    }
    painter.draw_ellipse_outline(center, r, r, 2.25, rgba(0.0, 0.0, 0.0, 0.6));
    painter.draw_ellipse_outline(center, r, r, 1.25, Color::from_rgb8(0xff, 0xff, 0xff));
}

pub(super) fn draw_move_highlight_box(painter: &mut D2dPainter<'_>, dst: RectF, emphasized: bool) {
    let pad = 4.0;
    let padded = RectF::new(
        dst.x - pad,
        dst.y - pad,
        dst.w + pad * 2.0,
        dst.h + pad * 2.0,
    );
    painter.draw_rect_outline(
        padded,
        1.5,
        rgba(0.0, 0.0, 0.0, if emphasized { 0.38 } else { 0.25 }),
    );
    let accent = if emphasized {
        rgba(0.73, 0.90, 0.99, 0.95)
    } else {
        rgba(0.89, 0.91, 0.94, 0.80)
    };
    painter.draw_dashed_rect_outline(padded, 1.5, accent);
}

pub(super) fn draw_drag_contour(painter: &mut D2dPainter<'_>, dst: RectF, accent: Color) {
    painter.draw_rect_outline(dst, 2.0, rgba(0.0, 0.0, 0.0, 0.55));
    painter.draw_dashed_rect_outline(dst, 1.5, accent);
}

pub(super) fn draw_zoom_pill(painter: &mut dyn Painter, win_w_dip: f32, zoom: f32) {
    let label = format!("{:.0}%", zoom * 100.0);
    let style = TextStyle {
        size_dip: 12.0,
        weight: 600,
        color: Color::from_rgb8(255, 255, 255),
        align: TextAlign::Center,
        wrap: false,
    };
    let (tw, th) = painter.measure_text(&label, 120.0, &style);
    let (pad_x, pad_y) = (10.0, 4.0);
    let w = (tw + pad_x * 2.0).max(48.0);
    let h = th + pad_y * 2.0;
    let rect = RectF::new((win_w_dip - w - 14.0).max(8.0), 14.0, w, h);
    painter.fill_rounded_rect(rect, 6.0, &Brush::Solid(rgba(0.06, 0.07, 0.09, 0.82)));
    painter.draw_text(
        &label,
        RectF::new(rect.x, rect.y + pad_y, rect.w, th),
        &style,
    );
}
