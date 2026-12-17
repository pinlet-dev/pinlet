use crate::{Brush, Color, Painter, PointF, RectF, TextStyle};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PaintOp {
    Clear(Color),
    Fill(RectF, Brush),
    Rounded(RectF, f32, Brush),
    Outline(RectF, f32, f32, Brush),
    Line(PointF, PointF, f32, Brush),
    Ellipse(PointF, f32, f32, Brush),
    Text(String, RectF, TextStyle),
    Measure(String, f32, TextStyle),
    Clip(RectF, f32),
    PopClip,
    Opacity(f32),
    PopOpacity,
}

#[derive(Debug, PartialEq, Eq)]
enum Layer {
    Clip,
    Opacity,
}

pub(crate) struct RecordingPainter {
    pub ops: Vec<PaintOp>,
    layers: Vec<Layer>,
    dpi_scale: f32,
}

impl Default for RecordingPainter {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl RecordingPainter {
    pub fn new(dpi_scale: f32) -> Self {
        Self {
            ops: Vec::new(),
            layers: Vec::new(),
            dpi_scale,
        }
    }

    pub fn assert_balanced(&self) {
        assert!(
            self.layers.is_empty(),
            "remaining layers: {:?}",
            self.layers
        );
    }

    pub fn texts(&self) -> impl Iterator<Item = (&str, RectF, &TextStyle)> {
        self.ops.iter().filter_map(|op| match op {
            PaintOp::Text(text, bounds, style) => Some((text.as_str(), *bounds, style)),
            _ => None,
        })
    }
}

impl Painter for RecordingPainter {
    fn clear(&mut self, color: Color) {
        self.ops.push(PaintOp::Clear(color));
    }

    fn fill_rect(&mut self, bounds: RectF, brush: &Brush) {
        self.ops.push(PaintOp::Fill(bounds, brush.clone()));
    }

    fn fill_rounded_rect(&mut self, bounds: RectF, radius: f32, brush: &Brush) {
        self.ops
            .push(PaintOp::Rounded(bounds, radius, brush.clone()));
    }

    fn stroke_rounded_rect(&mut self, bounds: RectF, radius: f32, width: f32, brush: &Brush) {
        self.ops
            .push(PaintOp::Outline(bounds, radius, width, brush.clone()));
    }

    fn stroke_line(&mut self, a: PointF, b: PointF, width: f32, brush: &Brush) {
        self.ops.push(PaintOp::Line(a, b, width, brush.clone()));
    }

    fn fill_ellipse(&mut self, center: PointF, rx: f32, ry: f32, brush: &Brush) {
        self.ops
            .push(PaintOp::Ellipse(center, rx, ry, brush.clone()));
    }

    fn draw_text(&mut self, text: &str, bounds: RectF, style: &TextStyle) {
        self.ops
            .push(PaintOp::Text(text.into(), bounds, style.clone()));
    }

    fn measure_text(&mut self, text: &str, max_width: f32, style: &TextStyle) -> (f32, f32) {
        self.ops
            .push(PaintOp::Measure(text.into(), max_width, style.clone()));
        let width = text.chars().count() as f32 * style.size_dip / 2.0;
        let lines = if style.wrap && max_width > 0.0 {
            (width / max_width).ceil().max(1.0)
        } else {
            1.0
        };
        (width.min(max_width), lines * style.size_dip * 1.25)
    }

    fn push_clip_rounded(&mut self, bounds: RectF, radius: f32) {
        self.layers.push(Layer::Clip);
        self.ops.push(PaintOp::Clip(bounds, radius));
    }

    fn pop_clip(&mut self) {
        assert_eq!(self.layers.pop(), Some(Layer::Clip));
        self.ops.push(PaintOp::PopClip);
    }

    fn push_opacity(&mut self, alpha: f32) {
        self.layers.push(Layer::Opacity);
        self.ops.push(PaintOp::Opacity(alpha));
    }

    fn pop_opacity(&mut self) {
        assert_eq!(self.layers.pop(), Some(Layer::Opacity));
        self.ops.push(PaintOp::PopOpacity);
    }

    fn dpi_scale(&self) -> f32 {
        self.dpi_scale
    }
}
