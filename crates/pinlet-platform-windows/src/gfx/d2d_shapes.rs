//! Direct2D shape helpers for screen annotation (rectangles, arrows, and mosaic tiles).

use pinlet_ui::{Color, PointF, RectF, TextStyle};
use windows::Win32::Graphics::Direct2D::{
    Common::{D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED},
    ID2D1Bitmap1, ID2D1Brush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_BITMAP_BRUSH_PROPERTIES1, D2D1_BRUSH_PROPERTIES, D2D1_CAP_STYLE_FLAT,
    D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_DASH, D2D1_DASH_STYLE_SOLID, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_INTERPOLATION_MODE, D2D1_LINE_JOIN_MITER, D2D1_LINE_JOIN_ROUND,
    D2D1_STROKE_STYLE_PROPERTIES,
};

use super::{
    d2d_painter::{line_points, native_color, native_rect, validate_length, D2dPainter},
    text::LiveTextLayoutMetrics,
};

impl D2dPainter<'_> {
    /// Draws a crisp axis-aligned rectangle outline with mitered corners.
    pub(crate) fn draw_rect_outline(&mut self, rect: RectF, width: f32, color: Color) {
        self.perform(|painter| {
            let rect = native_rect(rect)?;
            validate_length(width)?;
            let brush = painter.solid(color)?;
            // SAFETY: The rectangle, width, and context-owned brush stay live during DrawRectangle.
            unsafe {
                painter
                    .context
                    .DrawRectangle(&rect, &brush, width, None::<&ID2D1StrokeStyle>);
            }
            Ok(())
        });
    }

    /// Draws a dashed rectangle outline used as a live contour preview while dragging a mosaic.
    pub(crate) fn draw_dashed_rect_outline(&mut self, rect: RectF, width: f32, color: Color) {
        self.perform(|painter| {
            let rect = native_rect(rect)?;
            validate_length(width)?;
            let brush = painter.solid(color)?;
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_FLAT,
                endCap: D2D1_CAP_STYLE_FLAT,
                dashCap: D2D1_CAP_STYLE_FLAT,
                lineJoin: D2D1_LINE_JOIN_MITER,
                miterLimit: 4.0,
                dashStyle: D2D1_DASH_STYLE_DASH,
                dashOffset: 0.0,
            };
            // SAFETY: The context is live; its factory creates a stroke style from finite props.
            let style = unsafe {
                painter
                    .context
                    .GetFactory()?
                    .CreateStrokeStyle(&props, None)
            }?;
            // SAFETY: The rectangle, width, brush, and stroke style live through DrawRectangle.
            unsafe {
                painter
                    .context
                    .DrawRectangle(&rect, &brush, width, Some(&style));
            }
            Ok(())
        });
    }

    /// Draws an annotation arrow consisting of a shaft segment and a filled triangular arrowhead.
    pub(crate) fn draw_arrow(
        &mut self,
        shaft_start: PointF,
        shaft_end: PointF,
        head: [PointF; 3],
        width: f32,
        color: Color,
    ) {
        self.perform(|painter| {
            let shaft = line_points(shaft_start, shaft_end)?;
            let head_a = line_points(head[0], head[1])?;
            let head_b = line_points(head[2], head[0])?;
            validate_length(width)?;
            let brush = painter.solid(color)?;

            let props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_FLAT,
                dashCap: D2D1_CAP_STYLE_FLAT,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                dashStyle: D2D1_DASH_STYLE_SOLID,
                dashOffset: 0.0,
            };
            // SAFETY: The context is live; its factory creates the stroke style and path geometry.
            let factory = unsafe { painter.context.GetFactory() }?;
            // SAFETY: Finite stroke properties passed to a live Direct2D factory.
            let style = unsafe { factory.CreateStrokeStyle(&props, None) }?;
            // SAFETY: Validated endpoints, width, brush, and style remain live during DrawLine.
            unsafe {
                painter.context.DrawLine(
                    shaft.startPoint,
                    shaft.endPoint,
                    &brush,
                    width,
                    Some(&style),
                );
            }

            // SAFETY: Live factory creates a path geometry for the 3-vertex arrowhead triangle.
            let path = unsafe { factory.CreatePathGeometry() }?;
            // SAFETY: Opening, populating, and closing the path sink on this UI thread.
            unsafe {
                let sink = path.Open()?;
                sink.BeginFigure(head_a.startPoint, D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&[head_a.endPoint, head_b.startPoint]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                painter
                    .context
                    .FillGeometry(&path, &brush, None::<&ID2D1Brush>);
            }
            Ok(())
        });
    }

    /// Fills a batch of solid-colored rectangles while reusing a single D2D solid brush.
    pub(crate) fn fill_colored_rects(&mut self, rects: &[(RectF, Color)]) {
        if rects.is_empty() {
            return;
        }
        self.perform(|painter| {
            let brush = painter.solid(rects[0].1)?;
            for &(rect, color) in rects {
                let rect = native_rect(rect)?;
                let color = native_color(color)?;
                // SAFETY: The reused brush belongs to this live context and both values are finite.
                unsafe {
                    brush.SetColor(&color);
                    painter.context.FillRectangle(&rect, &brush);
                }
            }
            Ok(())
        });
    }

    /// Draws an ellipse outline (used for the live circular eraser brush cursor preview).
    pub(crate) fn draw_ellipse_outline(
        &mut self,
        center: PointF,
        rx: f32,
        ry: f32,
        width: f32,
        color: Color,
    ) {
        self.perform(|painter| {
            validate_length(rx)?;
            validate_length(ry)?;
            validate_length(width)?;
            let seg = line_points(center, center)?;
            let brush = painter.solid(color)?;
            let ellipse = D2D1_ELLIPSE {
                point: seg.startPoint,
                radiusX: rx,
                radiusY: ry,
            };
            // SAFETY: Finite ellipse, width, and context-owned brush stay live through DrawEllipse.
            unsafe {
                painter
                    .context
                    .DrawEllipse(&ellipse, &brush, width, None::<&ID2D1StrokeStyle>);
            }
            Ok(())
        });
    }

    /// Measures caret position and selection rects for a live text editor using DirectWrite.
    pub(crate) fn measure_live_text_caret(
        &mut self,
        text: &str,
        max_width: f32,
        style: &TextStyle,
        sel_start_utf16: u32,
        sel_end_utf16: u32,
    ) -> LiveTextLayoutMetrics {
        self.perform(|painter| {
            painter
                .text
                .measure_live_caret(text, max_width, style, sel_start_utf16, sel_end_utf16)
        })
        .unwrap_or_default()
    }

    /// Draws a round-capped freehand polyline painted with an original desktop `ID2D1Bitmap1`
    /// brush (used by `EraserStroke` to restore untouched frozen desktop pixels).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_bitmap_polyline(
        &mut self,
        bitmap: &ID2D1Bitmap1,
        clip_rect: RectF,
        origin_dip: PointF,
        scale_xy: f32,
        interpolation: D2D1_INTERPOLATION_MODE,
        points: &[PointF],
        width: f32,
    ) {
        if points.is_empty() {
            return;
        }
        self.perform(|painter| {
            validate_length(width)?;
            validate_length(scale_xy)?;
            let clip = native_rect(clip_rect)?;
            let _ = line_points(origin_dip, origin_dip)?;

            let bmp_props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: interpolation,
            };
            let mut brush_props = D2D1_BRUSH_PROPERTIES {
                opacity: 1.0,
                ..Default::default()
            };
            brush_props.transform.M11 = scale_xy;
            brush_props.transform.M22 = scale_xy;
            brush_props.transform.M31 = origin_dip.x;
            brush_props.transform.M32 = origin_dip.y;

            // SAFETY: Live device context and compatible source bitmap create an aligned brush.
            let brush = unsafe {
                painter
                    .context
                    .CreateBitmapBrush(bitmap, Some(&bmp_props), Some(&brush_props))
            }?;

            // SAFETY: Pushes an axis-aligned clip balanced unconditionally before returning.
            unsafe {
                painter
                    .context
                    .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            }
            let draw_result = (|| {
                if points.len() == 1 {
                    let pt = line_points(points[0], points[0])?;
                    let r = width * 0.5;
                    let ellipse = D2D1_ELLIPSE {
                        point: pt.startPoint,
                        radiusX: r,
                        radiusY: r,
                    };
                    // SAFETY: Finite ellipse and context-owned bitmap brush live through FillEllipse.
                    unsafe { painter.context.FillEllipse(&ellipse, &brush) };
                    return Ok(());
                }
                let props = D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                };
                // SAFETY: Live context factory creates a round-capped stroke style.
                let style = unsafe {
                    painter
                        .context
                        .GetFactory()?
                        .CreateStrokeStyle(&props, None)
                }?;
                for pair in points.windows(2) {
                    let seg = line_points(pair[0], pair[1])?;
                    // SAFETY: Validated endpoints, width, bitmap brush, and style stay live through DrawLine.
                    unsafe {
                        painter.context.DrawLine(
                            seg.startPoint,
                            seg.endPoint,
                            &brush,
                            width,
                            Some(&style),
                        );
                    }
                }
                Ok(())
            })();
            // SAFETY: Balances PushAxisAlignedClip above on this drawing context.
            unsafe { painter.context.PopAxisAlignedClip() };
            draw_result
        });
    }
}
