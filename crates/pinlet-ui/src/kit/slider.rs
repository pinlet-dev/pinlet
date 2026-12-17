use std::ops::RangeInclusive;

use super::{
    visual::{mix, paint_frame, CONTROL_HEIGHT},
    InputResult, UiNode, VisualState,
};
use crate::{
    input::{Key, NamedKey},
    theme::spacing,
    Brush, Painter, PointF, RectF, Theme, UiCursor, UiInput,
};

pub struct Slider {
    bounds: RectF,
    min: f32,
    max: f32,
    step: f64,
    value: f32,
    dragging: bool,
    changed: Option<f32>,
}

impl Slider {
    pub fn new(range: RangeInclusive<f32>, step: f32, value: f32) -> Self {
        let mut slider = Self::from_current_value(range, step, value);
        slider.value = slider.snap(f64::from(value));
        slider
    }

    /// Display a saved value at its original precision until the user edits it.
    pub(crate) fn from_current_value(range: RangeInclusive<f32>, step: f32, value: f32) -> Self {
        let (min, max) = range.into_inner();
        let (min, max) = if min.is_finite() && max.is_finite() && min <= max {
            (min, max)
        } else {
            (0.0, 0.0)
        };
        let step = if step.is_finite() && step > 0.0 {
            f64::from(step)
        } else if max > min {
            (f64::from(max) - f64::from(min)) / 100.0
        } else {
            1.0
        };
        let value = if value.is_nan() {
            min
        } else {
            value.clamp(min, max)
        };
        Self {
            bounds: RectF::default(),
            min,
            max,
            step,
            value,
            dragging: false,
            changed: None,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn take_change(&mut self) -> Option<f32> {
        self.changed.take()
    }

    /// Maps a client-local x coordinate onto the same track used for painting.
    pub fn value_at(&self, x: f32) -> f32 {
        let track = self.bounds.inset(spacing::SM);
        if track.w <= 0.0 || x.is_nan() {
            return self.value;
        }
        if x <= track.x {
            return self.min;
        }
        if x >= track.right() {
            return self.max;
        }
        let t = ((f64::from(x) - f64::from(track.x)) / f64::from(track.w)).clamp(0.0, 1.0);
        self.snap(f64::from(self.min) * (1.0 - t) + f64::from(self.max) * t)
    }

    fn span(&self) -> f64 {
        f64::from(self.max) - f64::from(self.min)
    }

    fn snap(&self, value: f64) -> f32 {
        let min = f64::from(self.min);
        let max = f64::from(self.max);
        if value.is_nan() || value <= min {
            return self.min;
        }
        if value >= max {
            return self.max;
        }
        (min + ((value - min) / self.step).round() * self.step).min(max) as f32
    }

    fn nudge(&self, direction: f64) -> f32 {
        let min = f64::from(self.min);
        let index = if direction < 0.0 && self.value == self.max {
            // The endpoint can be a shorter step than the interior grid.
            let last_grid = (self.span() / self.step).floor();
            let reaches_end = (min + last_grid * self.step) as f32 >= self.max;
            last_grid + f64::from(u8::from(!reaches_end))
        } else {
            ((f64::from(self.value) - min) / self.step).round()
        };
        self.snap(min + (index + direction) * self.step)
    }

    fn change(&mut self, value: f32) -> InputResult {
        if self.value == value {
            return InputResult::Handled;
        }
        self.value = value;
        self.changed = Some(value);
        InputResult::Redraw
    }
}

impl UiNode for Slider {
    fn measure(&self, _p: &mut dyn Painter, max_width: f32) -> (f32, f32) {
        (160.0_f32.min(max_width), CONTROL_HEIGHT)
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
        let height = spacing::XS.min(inner.h);
        let center_y = self.bounds.y + self.bounds.h / 2.0;
        let track = RectF::new(inner.x, center_y - height / 2.0, inner.w, height);
        let fraction = if self.span() > 0.0 {
            ((f64::from(self.value) - f64::from(self.min)) / self.span()) as f32
        } else {
            0.0
        };
        let filled = RectF::new(track.x, track.y, track.w * fraction, track.h);
        p.fill_rounded_rect(track, height / 2.0, &Brush::Solid(theme.secondary_text));
        p.fill_rounded_rect(filled, height / 2.0, &Brush::Solid(theme.accent));
        let radius = (6.0 + 2.0 * visual.pressed).min(self.bounds.h.min(self.bounds.w) / 2.0);
        let thumb = mix(theme.accent, theme.text, visual.hover * 0.2);
        p.fill_ellipse(
            PointF::new(filled.right(), center_y),
            radius,
            radius,
            &Brush::Solid(thumb),
        );
    }

    fn focusable(&self) -> bool {
        self.min < self.max
    }

    fn cursor(&self) -> UiCursor {
        UiCursor::ResizeHorizontal
    }

    fn drag_outside(&self) -> bool {
        true
    }

    fn handle_input(&mut self, input: UiInput) -> InputResult {
        match input {
            UiInput::PointerDown(point) => {
                self.dragging = true;
                self.change(self.value_at(point.x))
            }
            UiInput::PointerMove(point) if self.dragging => self.change(self.value_at(point.x)),
            UiInput::PointerUp(point) if self.dragging => {
                self.dragging = false;
                self.change(self.value_at(point.x))
            }
            UiInput::PointerCancel | UiInput::FocusLost => {
                self.dragging = false;
                InputResult::Handled
            }
            UiInput::KeyDown {
                key: Key::Named(key),
                modifiers,
                ..
            } if modifiers.is_empty() => {
                let value = match key {
                    NamedKey::Left | NamedKey::Down => self.nudge(-1.0),
                    NamedKey::Right | NamedKey::Up => self.nudge(1.0),
                    NamedKey::Home => self.min,
                    NamedKey::End => self.max,
                    _ => return InputResult::Ignored,
                };
                self.change(value)
            }
            _ => InputResult::Ignored,
        }
    }
}
