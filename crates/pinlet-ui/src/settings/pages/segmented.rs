use crate::{
    input::{Key, NamedKey},
    kit::{
        visual::{body_style, centered_line, paint_frame},
        InputResult, UiNode, VisualState,
    },
    theme::{radius, spacing},
    Brush, Painter, PointF, RectF, TextAlign, Theme, UiCursor, UiInput,
};

use super::form::CONTROL_HEIGHT;

pub(super) struct Segmented {
    bounds: RectF,
    labels: [&'static str; 2],
    right: bool,
    pressed: Option<bool>,
    changed: Option<bool>,
}

impl Segmented {
    pub fn new(labels: [&'static str; 2], right: bool) -> Self {
        Self {
            bounds: RectF::default(),
            labels,
            right,
            pressed: None,
            changed: None,
        }
    }

    #[allow(dead_code)]
    pub fn set_labels(&mut self, labels: [&'static str; 2]) {
        self.labels = labels;
    }

    pub fn take_change(&mut self) -> Option<bool> {
        self.changed.take()
    }

    fn choose(&mut self, right: bool) -> InputResult {
        if self.right == right {
            return InputResult::Handled;
        }
        self.right = right;
        self.changed = Some(right);
        InputResult::Redraw
    }

    fn side(&self, point: PointF) -> bool {
        point.x >= self.bounds.x + self.bounds.w / 2.0
    }
}

impl UiNode for Segmented {
    fn measure(&self, _p: &mut dyn Painter, max_width: f32) -> (f32, f32) {
        (max_width.min(180.0), CONTROL_HEIGHT)
    }

    fn layout(&mut self, bounds: RectF) {
        self.bounds = bounds;
    }

    fn bounds(&self) -> RectF {
        self.bounds
    }

    fn paint(&self, p: &mut dyn Painter, theme: &Theme, visual: VisualState) {
        paint_frame(p, self.bounds, theme, visual);
        let inner = self.bounds.inset(spacing::XS);
        let half = inner.w / 2.0;
        for (index, label) in self.labels.iter().enumerate() {
            let slot = RectF::new(inner.x + index as f32 * half, inner.y, half, inner.h);
            let color = if (index == 1) == self.right {
                p.fill_rounded_rect(slot, radius::XS, &Brush::Solid(theme.accent));
                theme.on_accent
            } else {
                theme.text
            };
            p.draw_text(
                label,
                centered_line(slot),
                &body_style(color, TextAlign::Center),
            );
        }
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> UiCursor {
        UiCursor::Hand
    }

    fn handle_input(&mut self, input: UiInput) -> InputResult {
        match input {
            UiInput::PointerDown(point) => {
                self.pressed = Some(self.side(point));
                InputResult::Handled
            }
            UiInput::PointerUp(point) => {
                let side = self.side(point);
                if self.pressed.take() == Some(side) {
                    self.choose(side)
                } else {
                    InputResult::Handled
                }
            }
            UiInput::PointerCancel | UiInput::FocusLost => {
                self.pressed = None;
                InputResult::Handled
            }
            UiInput::KeyDown {
                key: Key::Named(NamedKey::Left),
                modifiers,
                ..
            } if modifiers.is_empty() => self.choose(false),
            UiInput::KeyDown {
                key: Key::Named(NamedKey::Right),
                modifiers,
                ..
            } if modifiers.is_empty() => self.choose(true),
            _ if input.activation() => self.choose(!self.right),
            _ => InputResult::Ignored,
        }
    }
}
