use super::{
    visual::{body_style, centered_line, control_width, paint_frame, CONTROL_HEIGHT},
    InputResult, UiNode, VisualState,
};
use crate::{theme::spacing, Brush, Painter, PointF, RectF, TextAlign, Theme, UiCursor, UiInput};

const TRACK_WIDTH: f32 = 32.0;
const TRACK_HEIGHT: f32 = 16.0;

pub struct Toggle {
    label: String,
    bounds: RectF,
    value: bool,
    changed: Option<bool>,
}

impl Toggle {
    pub fn new(label: impl Into<String>, value: bool) -> Self {
        Self {
            label: label.into(),
            bounds: RectF::default(),
            value,
            changed: None,
        }
    }

    pub(crate) fn set_label(&mut self, label: &str) {
        label.clone_into(&mut self.label);
    }

    pub fn value(&self) -> bool {
        self.value
    }

    pub fn take_change(&mut self) -> Option<bool> {
        self.changed.take()
    }

    pub(crate) fn sync_value(&mut self, value: bool) {
        self.value = value;
        self.changed = None;
    }
}

impl UiNode for Toggle {
    fn measure(&self, p: &mut dyn Painter, max_width: f32) -> (f32, f32) {
        let extra = TRACK_WIDTH + spacing::SM;
        let label = control_width(p, &self.label, (max_width - extra).max(0.0));
        ((label + extra).min(max_width), CONTROL_HEIGHT)
    }

    fn layout(&mut self, bounds: RectF) {
        self.bounds = bounds;
    }

    fn bounds(&self) -> RectF {
        self.bounds
    }

    fn paint(&self, p: &mut dyn Painter, theme: &Theme, visual: VisualState) {
        paint_frame(p, self.bounds, theme, visual);
        let inner = self.bounds.inset(spacing::SM);
        let width = inner.w.min(TRACK_WIDTH);
        let height = inner.h.min(TRACK_HEIGHT).min(width);
        let y = inner.y + (inner.h - height) / 2.0;
        let track = RectF::new(inner.right() - width, y, width, height);
        let (x, track_color, thumb) = if self.value {
            (track.right() - height / 2.0, theme.accent, theme.on_accent)
        } else {
            (track.x + height / 2.0, theme.secondary_text, theme.control)
        };
        let thumb_r = height * 0.375;
        p.fill_rounded_rect(track, height / 2.0, &Brush::Solid(track_color));
        p.fill_ellipse(
            PointF::new(x, y + height / 2.0),
            thumb_r,
            thumb_r,
            &Brush::Solid(thumb),
        );
        let label = centered_line(RectF::new(
            inner.x,
            self.bounds.y,
            (track.x - inner.x - spacing::SM).max(0.0),
            self.bounds.h,
        ));
        p.draw_text(&self.label, label, &body_style(theme.text, TextAlign::Left));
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
            self.value = !self.value;
            self.changed = Some(self.value);
            return InputResult::Redraw;
        }
        InputResult::Ignored
    }
}
