use std::mem::ManuallyDrop;

use pinlet_ui::{Brush, Color, Painter, PointF, RectF, TextStyle};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::E_INVALIDARG,
        Graphics::{
            Direct2D::{
                Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_RECT_F},
                ID2D1Bitmap1, ID2D1Brush, ID2D1DeviceContext, ID2D1Geometry,
                ID2D1GradientStopCollection, ID2D1Layer, ID2D1RenderTarget, ID2D1SolidColorBrush,
                ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_CLIP,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
                D2D1_GAMMA_2_2, D2D1_INTERPOLATION_MODE, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
                D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND,
                D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
                D2D1_STROKE_STYLE_PROPERTIES,
            },
            DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        },
    },
};

use super::text::{encode_layout_text, TextCache};

#[derive(Copy, Clone, PartialEq, Eq)]
enum LayerKind {
    Clip,
    Opacity,
    AxisClip,
}

struct Layer {
    kind: LayerKind,
    _mask: Option<ID2D1Geometry>,
}

/// Direct2D painter borrowed from an active UI-thread drawing session.
pub struct D2dPainter<'a> {
    pub(super) context: &'a ID2D1DeviceContext,
    pub(super) text: &'a mut TextCache,
    dpi: f32,
    layers: Vec<Layer>,
    error: Option<Error>,
}

impl<'a> D2dPainter<'a> {
    pub(crate) fn new(context: &'a ID2D1DeviceContext, text: &'a mut TextCache, dpi: f32) -> Self {
        Self {
            context,
            text,
            dpi,
            layers: Vec::new(),
            error: None,
        }
    }

    /// Reports errors from Painter calls and closes any remaining layers.
    /// The caller must still end the Direct2D draw session.
    pub fn finish(mut self) -> Result<()> {
        if self.error.is_none() && !self.layers.is_empty() {
            self.error = Some(invalid("Unbalanced Direct2D clip or opacity stack"));
        }
        self.unwind_layers();
        self.error.take().map_or(Ok(()), Err)
    }

    pub(crate) fn draw_bitmap(&mut self, bitmap: &ID2D1Bitmap1, destination: RectF) {
        self.draw_bitmap_with_interpolation(
            bitmap,
            destination,
            D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
        );
    }

    pub(crate) fn draw_bitmap_with_interpolation(
        &mut self,
        bitmap: &ID2D1Bitmap1,
        destination: RectF,
        interpolation: D2D1_INTERPOLATION_MODE,
    ) {
        self.perform(|painter| {
            let destination = native_rect(destination)?;
            // SAFETY: The live bitmap was created on this drawing context's device.
            // The full source maps to the finite destination for this draw.
            unsafe {
                painter.context.DrawBitmap(
                    bitmap,
                    Some(&destination),
                    1.0,
                    interpolation,
                    None,
                    None,
                )
            };
            Ok(())
        });
    }

    pub(crate) fn push_axis_clip(&mut self, bounds: RectF) {
        self.perform(|painter| {
            let bounds = native_rect(bounds)?;
            // SAFETY: The borrowed context is drawing. A stack entry tracks this clip.
            unsafe {
                painter
                    .context
                    .PushAxisAlignedClip(&bounds, D2D1_ANTIALIAS_MODE_ALIASED)
            };
            painter.layers.push(Layer {
                kind: LayerKind::AxisClip,
                _mask: None,
            });
            Ok(())
        });
    }

    pub(crate) fn pop_axis_clip(&mut self) {
        self.pop_layer(LayerKind::AxisClip);
    }

    /// Draws a smooth round-capped freehand polyline using a single brush and stroke style.
    pub(crate) fn draw_freehand_polyline(&mut self, points: &[PointF], width: f32, color: Color) {
        if points.is_empty() {
            return;
        }
        self.perform(|painter| {
            validate_length(width)?;
            let brush = painter.solid(color)?;
            if points.len() == 1 {
                validate_point(points[0])?;
                let r = width * 0.5;
                let mut ellipse = D2D1_ELLIPSE {
                    radiusX: r,
                    radiusY: r,
                    ..Default::default()
                };
                ellipse.point.X = points[0].x;
                ellipse.point.Y = points[0].y;
                // SAFETY: The ellipse is finite and the brush belongs to this live context.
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
            // SAFETY: The context is live; its factory creates a stroke style from finite props.
            let style = unsafe {
                painter
                    .context
                    .GetFactory()?
                    .CreateStrokeStyle(&props, None)
            }?;
            for pair in points.windows(2) {
                let seg = line_points(pair[0], pair[1])?;
                // SAFETY: Endpoints, width, brush, and stroke style all live through DrawLine.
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
        });
    }

    pub(super) fn perform<T>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Option<T> {
        if self.error.is_some() {
            return None;
        }
        match operation(self) {
            Ok(value) => Some(value),
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }

    fn brush(&self, brush: &Brush) -> Result<ID2D1Brush> {
        match brush {
            Brush::Solid(color) => self.solid(*color).map(Into::into),
            Brush::LinearGradient { from, to, stops } => {
                let points = line_points(*from, *to)?;
                let stops = self.gradient_stops(stops)?;
                // SAFETY: The brush properties and gradient collection are live and this context owns the collection.
                unsafe {
                    self.context
                        .CreateLinearGradientBrush(&points, None, &stops)
                }
                .map(Into::into)
            }
            Brush::RadialGradient {
                center,
                radius,
                stops,
            } => {
                if !radius.is_finite() || *radius <= 0.0 {
                    return Err(invalid(
                        "Radial gradient radius must be positive and finite",
                    ));
                }
                validate_point(*center)?;
                let mut properties = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    radiusX: *radius,
                    radiusY: *radius,
                    ..Default::default()
                };
                properties.center.X = center.x;
                properties.center.Y = center.y;
                let stops = self.gradient_stops(stops)?;
                // SAFETY: The brush properties and gradient collection are live and this context owns the collection.
                unsafe {
                    self.context
                        .CreateRadialGradientBrush(&properties, None, &stops)
                }
                .map(Into::into)
            }
        }
    }

    pub(super) fn solid(&self, color: Color) -> Result<ID2D1SolidColorBrush> {
        let color = native_color(color)?;
        // SAFETY: The color is a live value for the call and the context remains borrowed.
        unsafe { self.context.CreateSolidColorBrush(&color, None) }
    }

    fn gradient_stops(&self, stops: &[(f32, Color)]) -> Result<ID2D1GradientStopCollection> {
        if stops.is_empty() || u32::try_from(stops.len()).is_err() {
            return Err(invalid(
                "Direct2D needs a nonempty gradient stop collection within its size limit",
            ));
        }
        let stops = stops
            .iter()
            .map(|&(position, color)| {
                if !position.is_finite() {
                    return Err(invalid("Gradient stop positions must be finite"));
                }
                Ok(D2D1_GRADIENT_STOP {
                    position,
                    color: native_color(color)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        // SAFETY: The checked-length slice contains live, finite stop values.
        unsafe {
            ID2D1RenderTarget::CreateGradientStopCollection(
                self.context,
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )
        }
    }

    fn push_layer(
        &mut self,
        kind: LayerKind,
        bounds: D2D_RECT_F,
        mask: Option<ID2D1Geometry>,
        opacity: f32,
    ) {
        let mut parameters = D2D1_LAYER_PARAMETERS1 {
            contentBounds: bounds,
            geometricMask: ManuallyDrop::new(mask),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            opacity,
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            ..Default::default()
        };
        parameters.maskTransform.M11 = 1.0;
        parameters.maskTransform.M22 = 1.0;
        // SAFETY: The context is in a draw session. Parameters are live during PushLayer.
        // The stored COM reference keeps its optional mask alive through PopLayer.
        unsafe { self.context.PushLayer(&parameters, None::<&ID2D1Layer>) };
        self.layers.push(Layer {
            kind,
            _mask: ManuallyDrop::into_inner(parameters.geometricMask),
        });
    }

    fn pop_layer(&mut self, expected: LayerKind) {
        if self.error.is_some() {
            return;
        }
        if self
            .layers
            .last()
            .is_some_and(|layer| layer.kind == expected)
        {
            self.pop_top_layer();
        } else {
            self.error = Some(invalid(
                "Direct2D clip and opacity layers must be popped in reverse order",
            ));
        }
    }

    fn pop_top_layer(&mut self) {
        if let Some(layer) = self.layers.pop() {
            // SAFETY: Each entry records a matching push in this draw session.
            // Its optional geometry stays alive through the pop.
            unsafe {
                if layer.kind == LayerKind::AxisClip {
                    self.context.PopAxisAlignedClip();
                } else {
                    self.context.PopLayer();
                }
            }
        }
    }

    fn unwind_layers(&mut self) {
        while !self.layers.is_empty() {
            self.pop_top_layer();
        }
    }
}

impl Drop for D2dPainter<'_> {
    fn drop(&mut self) {
        self.unwind_layers();
    }
}

impl Painter for D2dPainter<'_> {
    fn clear(&mut self, color: Color) {
        self.perform(|painter| {
            let color = native_color(color)?;
            // SAFETY: The borrowed context is in a draw session, and the color lives through Clear.
            unsafe { painter.context.Clear(Some(&color)) };
            Ok(())
        });
    }

    fn fill_rect(&mut self, rect: RectF, brush: &Brush) {
        self.perform(|painter| {
            let rect = native_rect(rect)?;
            let brush = painter.brush(brush)?;
            // SAFETY: The rectangle and brush are live, and the brush belongs to this context.
            unsafe { painter.context.FillRectangle(&rect, &brush) };
            Ok(())
        });
    }

    fn fill_rounded_rect(&mut self, rect: RectF, radius: f32, brush: &Brush) {
        self.perform(|painter| {
            let rect = rounded_rect(rect, radius)?;
            let brush = painter.brush(brush)?;
            // SAFETY: The rectangle and brush are live, and the brush belongs to this context.
            unsafe { painter.context.FillRoundedRectangle(&rect, &brush) };
            Ok(())
        });
    }

    fn stroke_rounded_rect(&mut self, rect: RectF, radius: f32, width: f32, brush: &Brush) {
        self.perform(|painter| {
            let rect = rounded_rect(rect, radius)?;
            validate_length(width)?;
            let brush = painter.brush(brush)?;
            // SAFETY: The rectangle, valid width and context-owned brush live through drawing.
            unsafe {
                painter.context.DrawRoundedRectangle(
                    &rect,
                    &brush,
                    width,
                    None::<&ID2D1StrokeStyle>,
                )
            };
            Ok(())
        });
    }

    fn stroke_line(&mut self, a: PointF, b: PointF, width: f32, brush: &Brush) {
        self.perform(|painter| {
            let points = line_points(a, b)?;
            validate_length(width)?;
            let brush = painter.brush(brush)?;
            // SAFETY: The endpoints and width are finite, and the brush belongs to this context.
            unsafe {
                painter.context.DrawLine(
                    points.startPoint,
                    points.endPoint,
                    &brush,
                    width,
                    None::<&ID2D1StrokeStyle>,
                )
            };
            Ok(())
        });
    }

    fn fill_ellipse(&mut self, center: PointF, rx: f32, ry: f32, brush: &Brush) {
        self.perform(|painter| {
            validate_point(center)?;
            validate_length(rx)?;
            validate_length(ry)?;
            let mut ellipse = D2D1_ELLIPSE {
                radiusX: rx,
                radiusY: ry,
                ..Default::default()
            };
            ellipse.point.X = center.x;
            ellipse.point.Y = center.y;
            let brush = painter.brush(brush)?;
            // SAFETY: The ellipse is live and finite, and the brush belongs to this context.
            unsafe { painter.context.FillEllipse(&ellipse, &brush) };
            Ok(())
        });
    }

    fn draw_text(&mut self, text: &str, rect: RectF, style: &TextStyle) {
        if text.is_empty() {
            return;
        }
        self.perform(|painter| {
            let rect = native_rect(rect)?;
            let brush = painter.solid(style.color)?;
            let text = encode_layout_text(text)?;
            let format = painter.text.format(style)?;
            // SAFETY: The length-checked UTF-16 slice, rectangle, format, and context-owned brush
            // all stay live through DrawText.
            unsafe {
                painter.context.DrawText(
                    &text,
                    &format,
                    &rect,
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    DWRITE_MEASURING_MODE_NATURAL,
                )
            };
            Ok(())
        });
    }

    fn measure_text(&mut self, text: &str, max_width: f32, style: &TextStyle) -> (f32, f32) {
        self.perform(|painter| painter.text.measure(text, max_width, style))
            .unwrap_or_default()
    }

    fn push_clip_rounded(&mut self, rect: RectF, radius: f32) {
        self.perform(|painter| {
            let rounded = rounded_rect(rect, radius)?;
            // SAFETY: The context is live. Its factory creates a geometry from this live rounded rectangle.
            let mask = unsafe {
                painter
                    .context
                    .GetFactory()?
                    .CreateRoundedRectangleGeometry(&rounded)
            }?;
            painter.push_layer(LayerKind::Clip, rounded.rect, Some(mask.into()), 1.0);
            Ok(())
        });
    }

    fn pop_clip(&mut self) {
        self.pop_layer(LayerKind::Clip);
    }

    fn push_opacity(&mut self, alpha: f32) {
        self.perform(|painter| {
            if !alpha.is_finite() {
                return Err(invalid("Layer opacity must be finite"));
            }
            // SAFETY: The context has a live drawing target. GetSize reports its DIP bounds.
            let size = unsafe { painter.context.GetSize() };
            let bounds = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: size.width,
                bottom: size.height,
            };
            painter.push_layer(LayerKind::Opacity, bounds, None, alpha.clamp(0.0, 1.0));
            Ok(())
        });
    }

    fn pop_opacity(&mut self) {
        self.pop_layer(LayerKind::Opacity);
    }

    fn dpi_scale(&self) -> f32 {
        self.dpi / 96.0
    }
}

fn invalid(message: &str) -> Error {
    Error::new(E_INVALIDARG, message)
}

fn validate_point(point: PointF) -> Result<()> {
    if point.x.is_finite() && point.y.is_finite() {
        Ok(())
    } else {
        Err(invalid("Direct2D positions must be finite"))
    }
}

pub(super) fn validate_length(length: f32) -> Result<()> {
    if length.is_finite() && length >= 0.0 {
        Ok(())
    } else {
        Err(invalid("Direct2D lengths must be finite and nonnegative"))
    }
}

pub(super) fn native_rect(rect: RectF) -> Result<D2D_RECT_F> {
    validate_length(rect.w)?;
    validate_length(rect.h)?;
    validate_point(PointF {
        x: rect.x,
        y: rect.y,
    })?;
    let right = rect.x + rect.w;
    let bottom = rect.y + rect.h;
    validate_point(PointF {
        x: right,
        y: bottom,
    })?;
    Ok(D2D_RECT_F {
        left: rect.x,
        top: rect.y,
        right,
        bottom,
    })
}

fn rounded_rect(rect: RectF, radius: f32) -> Result<D2D1_ROUNDED_RECT> {
    validate_length(radius)?;
    let bounds = native_rect(rect)?;
    let radius = radius.min(rect.w.min(rect.h) / 2.0);
    Ok(D2D1_ROUNDED_RECT {
        rect: bounds,
        radiusX: radius,
        radiusY: radius,
    })
}

// This public projection provides typed D2D vectors without adding a numerics dependency.
pub(super) fn line_points(a: PointF, b: PointF) -> Result<D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES> {
    validate_point(a)?;
    validate_point(b)?;
    let mut points = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
    points.startPoint.X = a.x;
    points.startPoint.Y = a.y;
    points.endPoint.X = b.x;
    points.endPoint.Y = b.y;
    Ok(points)
}

pub(super) fn native_color(color: Color) -> Result<D2D1_COLOR_F> {
    let [r, g, b, a] = [color.r, color.g, color.b, color.a];
    if [r, g, b, a].iter().any(|channel| !channel.is_finite()) {
        return Err(invalid("Direct2D color channels must be finite"));
    }
    Ok(D2D1_COLOR_F {
        r: r.clamp(0.0, 1.0),
        g: g.clamp(0.0, 1.0),
        b: b.clamp(0.0, 1.0),
        a: a.clamp(0.0, 1.0),
    })
}
