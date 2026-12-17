use pinlet_core::{
    geometry::{MonitorId, MonitorInfo, PhysPoint, PhysSize, ScreenRect},
    selection::{format_selection, place_hud, DragTracker, HUD_GAP_DIP},
};
use pinlet_ui::{Brush, Color, Painter, PointF, RectF, TextAlign, TextStyle};
use windows::{core::Result, Win32::Graphics::Direct2D::ID2D1Bitmap1};

use crate::gfx::WindowSurface;

use super::{
    color_picker_render::{draw_ocr_highlights, draw_overlay_toast_pill},
    ocr_state::OcrOverlayState,
    selection_toolbar::{draw_locked_toolbar, draw_toolbar, OverlayMode},
};

#[derive(Clone, Copy)]
pub(super) struct SelectionView {
    pub pointer: Option<(MonitorId, PhysPoint)>,
    pub drag: Option<DragTracker>,
    pub locked: Option<(MonitorId, ScreenRect)>,
    pub has_started_drag: bool,
    pub mode: OverlayMode,
}

impl Default for SelectionView {
    fn default() -> Self {
        Self {
            pointer: None,
            drag: None,
            locked: None,
            has_started_drag: false,
            mode: OverlayMode::Capture,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    surface: &mut WindowSurface,
    bitmap: Option<&ID2D1Bitmap1>,
    monitor: &MonitorInfo,
    desktop_bounds: ScreenRect,
    user_accent: Color,
    view: SelectionView,
    ocr: &OcrOverlayState,
) -> Result<()> {
    let mut draw = surface.begin_draw()?;
    let mut painter = draw.painter();
    let scale = painter.dpi_scale();
    let bounds = dip_rect(monitor.bounds, monitor.bounds, scale);
    let accent = view.mode.accent(user_accent);
    let active_rect = view
        .drag
        .filter(|drag| drag.monitor_id() == monitor.id)
        .map(|drag| drag.rect())
        .or_else(|| {
            view.locked
                .filter(|(id, _)| *id == monitor.id)
                .map(|(_, rect)| rect)
        })
        .filter(|rect| !rect.is_empty());
    let cutout = active_rect.map(|rect| dip_rect(rect, monitor.bounds, scale));

    if let Some(bitmap) = bitmap.filter(|_| !view.mode.is_transparent()) {
        painter.draw_bitmap(bitmap, bounds);
        painter.fill_rect(bounds, &Brush::Solid(black(0.45)));
        if let Some(cutout) = cutout {
            painter.push_axis_clip(cutout);
            painter.draw_bitmap(bitmap, bounds);
            painter.pop_axis_clip();
        }
    } else {
        painter.clear(Color::TRANSPARENT);
        let scrim = Brush::Solid(black(0.32));
        if let Some(cutout) = cutout {
            draw_transparent_scrim(&mut painter, bounds, cutout, &scrim);
        } else {
            painter.fill_rect(bounds, &scrim);
        }
    }

    if let Some(cutout) = cutout {
        let brush = Brush::Solid(accent);
        painter.stroke_rounded_rect(cutout, 0.0, 2.0, &brush);
        draw_grips(&mut painter, cutout, &brush);
    }
    if view.mode == OverlayMode::Capture && !ocr.highlight_rects.is_empty() {
        let ox = (monitor.bounds.x - desktop_bounds.x) as f32;
        let oy = (monitor.bounds.y - desktop_bounds.y) as f32;
        let rects_dip: Vec<RectF> = ocr
            .highlight_rects
            .iter()
            .map(|r| {
                RectF::new(
                    (r.x - ox) / scale,
                    (r.y - oy) / scale,
                    r.w / scale,
                    r.h / scale,
                )
            })
            .filter(|r| r.right() > 0.0 && r.bottom() > 0.0 && r.x < bounds.w && r.y < bounds.h)
            .collect();
        draw_ocr_highlights(&mut painter, &rects_dip);
    }
    let monitor_ptr = view
        .pointer
        .filter(|(id, _)| *id == monitor.id)
        .map(|(_, pt)| pt);
    if !view.has_started_drag {
        draw_toolbar(&mut painter, monitor, view.mode, accent, monitor_ptr);
    }
    let locked_here = view
        .locked
        .filter(|(id, _)| {
            *id == monitor.id && view.mode == OverlayMode::Capture && view.drag.is_none()
        })
        .map(|(_, rect)| rect);
    if let Some(locked_rect) = locked_here {
        draw_locked_toolbar(&mut painter, monitor, locked_rect, accent, monitor_ptr);
    }
    if let Some((id, cursor)) = view.pointer.filter(|(id, _)| *id == monitor.id) {
        let point = ScreenRect::new(cursor.x, cursor.y, 0, 0);
        if view.drag.is_none() && view.locked.is_none() && !ocr.is_dragging() {
            let point = dip_rect(point, monitor.bounds, scale);
            let brush = Brush::Solid(Color { a: 0.55, ..accent });
            painter.stroke_line(
                PointF { x: 0.0, y: point.y },
                PointF {
                    x: bounds.w,
                    y: point.y,
                },
                1.0,
                &brush,
            );
            painter.stroke_line(
                PointF { x: point.x, y: 0.0 },
                PointF {
                    x: point.x,
                    y: bounds.h,
                },
                1.0,
                &brush,
            );
        }
        let selection = view
            .drag
            .filter(|drag| drag.monitor_id() == id)
            .map(|drag| drag.rect())
            .or_else(|| view.locked.filter(|(m, _)| *m == id).map(|(_, r)| r))
            .unwrap_or(point);
        let hint =
            (!view.has_started_drag).then_some(crate::system::locale::strings().selection_hint);
        draw_hud(&mut painter, monitor.bounds, cursor, selection, hint);
        if let Some(toast) = ocr.toast_text() {
            draw_overlay_toast_pill(&mut painter, bounds.w, 64.0, toast);
        }
    }
    painter.finish()?;
    draw.end_draw()?;
    surface.present()
}

fn draw_transparent_scrim(painter: &mut dyn Painter, bounds: RectF, cutout: RectF, scrim: &Brush) {
    let top_h = (cutout.y - bounds.y).max(0.0);
    let bottom_y = cutout.bottom().min(bounds.bottom());
    let bottom_h = (bounds.bottom() - bottom_y).max(0.0);
    let left_w = (cutout.x - bounds.x).max(0.0);
    let right_x = cutout.right().min(bounds.right());
    let right_w = (bounds.right() - right_x).max(0.0);
    if top_h > 0.0 {
        painter.fill_rect(RectF::new(bounds.x, bounds.y, bounds.w, top_h), scrim);
    }
    if bottom_h > 0.0 {
        painter.fill_rect(RectF::new(bounds.x, bottom_y, bounds.w, bottom_h), scrim);
    }
    if left_w > 0.0 {
        painter.fill_rect(RectF::new(bounds.x, cutout.y, left_w, cutout.h), scrim);
    }
    if right_w > 0.0 {
        painter.fill_rect(RectF::new(right_x, cutout.y, right_w, cutout.h), scrim);
    }
}

fn draw_grips(painter: &mut dyn Painter, rect: RectF, brush: &Brush) {
    let center_x = rect.x + rect.w * 0.5;
    let center_y = rect.y + rect.h * 0.5;
    let right = rect.x + rect.w;
    let bottom = rect.y + rect.h;
    let side = 4.0_f32.min(rect.w).min(rect.h);
    for (x, y) in [
        (rect.x, rect.y),
        (center_x, rect.y),
        (right, rect.y),
        (rect.x, center_y),
        (right, center_y),
        (rect.x, bottom),
        (center_x, bottom),
        (right, bottom),
    ] {
        painter.fill_rect(
            RectF::new(x - side * 0.5, y - side * 0.5, side, side),
            brush,
        );
    }
    for (inner, outer) in [
        (
            PointF {
                x: center_x,
                y: rect.y,
            },
            PointF {
                x: center_x,
                y: rect.y - 7.0,
            },
        ),
        (
            PointF {
                x: center_x,
                y: bottom,
            },
            PointF {
                x: center_x,
                y: bottom + 7.0,
            },
        ),
        (
            PointF {
                x: rect.x,
                y: center_y,
            },
            PointF {
                x: rect.x - 7.0,
                y: center_y,
            },
        ),
        (
            PointF {
                x: right,
                y: center_y,
            },
            PointF {
                x: right + 7.0,
                y: center_y,
            },
        ),
    ] {
        painter.stroke_line(inner, outer, 1.0, brush);
    }
}

fn draw_hud(
    painter: &mut dyn Painter,
    monitor: ScreenRect,
    cursor: PhysPoint,
    selection: ScreenRect,
    hint: Option<&str>,
) {
    const PADDING_X: f32 = 9.0;
    const PADDING_Y: f32 = 5.0;
    const LINE_GAP: f32 = 2.0;
    let metrics_style = TextStyle {
        size_dip: 12.0,
        weight: 400,
        color: Color::from_rgb8(255, 255, 255),
        align: TextAlign::Left,
        wrap: false,
    };
    let hint_style = TextStyle {
        size_dip: 11.0,
        color: Color {
            a: 0.6,
            ..metrics_style.color
        },
        ..metrics_style.clone()
    };
    let scale = painter.dpi_scale();
    let available = monitor.w as f32 / scale;
    let metrics = format_selection(&selection);
    let (text_w, text_h) = painter.measure_text(&metrics, available, &metrics_style);
    let (hint_w, hint_h) = hint.map_or((0.0, 0.0), |text| {
        painter.measure_text(text, available, &hint_style)
    });
    let width = text_w.max(hint_w) + PADDING_X * 2.0;
    let height = text_h + hint_h + PADDING_Y * 2.0 + if hint.is_some() { LINE_GAP } else { 0.0 };
    let size = PhysSize::new(
        (width * scale).ceil() as u32,
        (height * scale).ceil() as u32,
    );
    let physical = place_hud(
        cursor,
        size,
        &monitor,
        (HUD_GAP_DIP as f32 * scale).round() as u32,
    );
    let bounds = dip_rect(physical, monitor, scale);
    painter.fill_rounded_rect(bounds, 9.0, &Brush::Solid(black(0.85)));
    let text_width = (bounds.w - PADDING_X * 2.0).max(0.0);
    let text_height = (bounds.h - PADDING_Y * 2.0).max(0.0);
    let x = bounds.x + PADDING_X;
    let y = bounds.y + PADDING_Y;
    painter.draw_text(
        &metrics,
        RectF::new(x, y, text_width, text_h.min(text_height)),
        &metrics_style,
    );
    if let Some(hint) = hint {
        let line = text_h + LINE_GAP;
        painter.draw_text(
            hint,
            RectF::new(
                x,
                y + line,
                text_width,
                hint_h.min((text_height - line).max(0.0)),
            ),
            &hint_style,
        );
    }
}

fn dip_rect(rect: ScreenRect, monitor: ScreenRect, scale: f32) -> RectF {
    let local = rect.to_local(monitor.origin());
    RectF::new(
        local.x as f32 / scale,
        local.y as f32 / scale,
        local.w as f32 / scale,
        local.h as f32 / scale,
    )
}

fn black(alpha: f32) -> Color {
    Color {
        a: alpha,
        ..Color::from_rgb8(0, 0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_monitor_hud_flips_in_physical_pixels_before_dip_conversion() {
        let monitor = ScreenRect::new(-2560, -1440, 2560, 1440);
        let point = PhysPoint { x: -10, y: -5 };
        let hud = place_hud(point, PhysSize::new(180, 60), &monitor, 21);
        assert_eq!(hud, ScreenRect::new(-211, -86, 180, 60));
        assert_eq!(
            dip_rect(hud, monitor, 1.5),
            RectF::new(2349.0 / 1.5, 1354.0 / 1.5, 120., 40.)
        );
    }
}
