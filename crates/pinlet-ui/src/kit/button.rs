use super::{
    visual::{body_style, centered_line, control_width, paint_frame, CONTROL_HEIGHT},
    InputResult, UiNode, VisualState,
};
use crate::{theme::spacing, Painter, RectF, TextAlign, Theme, UiCursor, UiInput};

pub struct Button {
    label: String,
    bounds: RectF,
    clicked: bool,
}

impl Button {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            bounds: RectF::default(),
            clicked: false,
        }
    }

    pub fn take_clicked(&mut self) -> bool {
        std::mem::take(&mut self.clicked)
    }

    pub(crate) fn set_label(&mut self, label: &str) {
        if self.label != label {
            self.label.clear();
            self.label.push_str(label);
        }
    }
}

impl UiNode for Button {
    fn measure(&self, p: &mut dyn Painter, max_width: f32) -> (f32, f32) {
        (control_width(p, &self.label, max_width), CONTROL_HEIGHT)
    }

    fn layout(&mut self, bounds: RectF) {
        self.bounds = bounds;
    }

    fn bounds(&self) -> RectF {
        self.bounds
    }

    fn paint(&self, p: &mut dyn Painter, theme: &Theme, visual: VisualState) {
        paint_frame(p, self.bounds, theme, visual);
        let label = centered_line(self.bounds.inset(spacing::XS));
        p.draw_text(
            &self.label,
            label,
            &body_style(theme.text, TextAlign::Center),
        );
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> UiCursor {
        UiCursor::Hand
    }

    fn handle_input(&mut self, input: UiInput) -> InputResult {
        if matches!(input, UiInput::PointerDown(_)) {
            return InputResult::Handled;
        }
        if matches!(input, UiInput::PointerUp(_)) || input.activation() {
            self.clicked = true;
            return InputResult::Redraw;
        }
        InputResult::Ignored
    }
}
