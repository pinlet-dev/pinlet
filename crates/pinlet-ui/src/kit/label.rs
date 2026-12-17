use super::{visual::body_style, UiNode, VisualState};
use crate::{Color, Painter, RectF, TextAlign, Theme};

pub struct Label {
    text: String,
    bounds: RectF,
    wrap: bool,
}

impl Label {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            bounds: RectF::default(),
            wrap: false,
        }
    }

    pub fn with_wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }
}

impl UiNode for Label {
    fn measure(&self, p: &mut dyn Painter, max_width: f32) -> (f32, f32) {
        let mut style = body_style(Color::TRANSPARENT, TextAlign::Left);
        style.wrap = self.wrap;
        let (width, height) = p.measure_text(&self.text, max_width, &style);
        (width.min(max_width), height)
    }

    fn layout(&mut self, bounds: RectF) {
        self.bounds = bounds;
    }

    fn bounds(&self) -> RectF {
        self.bounds
    }

    fn paint(&self, p: &mut dyn Painter, theme: &Theme, _visual: VisualState) {
        let mut style = body_style(theme.text, TextAlign::Left);
        style.wrap = self.wrap;
        p.draw_text(&self.text, self.bounds, &style);
    }
}
