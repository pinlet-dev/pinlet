/// An sRGB color with straight alpha.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    pub const fn from_rgb8(r: u8, g: u8, b: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: 1.0,
        }
    }

    pub(crate) fn with_opacity(self, alpha: f32) -> Self {
        Self {
            a: self.a * alpha,
            ..self
        }
    }
}

/// A rectangle in device-independent pixels.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn contains(self, point: PointF) -> bool {
        self.x <= point.x && point.x < self.right() && self.y <= point.y && point.y < self.bottom()
    }

    pub fn inset(self, amount: f32) -> Self {
        let x = amount.min(self.w / 2.0);
        let y = amount.min(self.h / 2.0);
        Self::new(self.x + x, self.y + y, self.w - 2.0 * x, self.h - 2.0 * y)
    }
}

/// A point in device-independent pixels.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PointF {
    pub x: f32,
    pub y: f32,
}

impl PointF {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Brush {
    Solid(Color),
    LinearGradient {
        from: PointF,
        to: PointF,
        stops: Vec<(f32, Color)>,
    },
    RadialGradient {
        center: PointF,
        radius: f32,
        stops: Vec<(f32, Color)>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub size_dip: f32,
    pub weight: u16,
    pub color: Color,
    pub align: TextAlign,
    pub wrap: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// A drawing target owned by the UI thread. The backend applies DPI scaling to DIP coordinates.
pub trait Painter {
    fn clear(&mut self, color: Color);
    fn fill_rect(&mut self, r: RectF, brush: &Brush);
    fn fill_rounded_rect(&mut self, r: RectF, radius: f32, brush: &Brush);
    fn stroke_rounded_rect(&mut self, r: RectF, radius: f32, width: f32, brush: &Brush);
    fn stroke_line(&mut self, a: PointF, b: PointF, width: f32, brush: &Brush);
    fn fill_ellipse(&mut self, center: PointF, rx: f32, ry: f32, brush: &Brush);
    fn draw_text(&mut self, text: &str, r: RectF, style: &TextStyle);
    fn measure_text(&mut self, text: &str, max_width: f32, style: &TextStyle) -> (f32, f32);
    fn push_clip_rounded(&mut self, r: RectF, radius: f32);
    fn pop_clip(&mut self);
    fn push_opacity(&mut self, alpha: f32);
    fn pop_opacity(&mut self);
    fn dpi_scale(&self) -> f32;
}
