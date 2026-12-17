use super::{
    visual::{focus_ring, mix},
    InputResult, UiNode, VisualState,
};
use crate::{
    input::{Key, NamedKey},
    theme::spacing,
    Brush, Painter, RectF, Theme, UiInput,
};

const WHEEL_STEP: f32 = 3.0 * spacing::MD;

/// A vertical viewport with a clamped offset. The caller supplies the content.
#[derive(Default)]
pub struct Scroll {
    bounds: RectF,
    content_height: f32,
    offset: f32,
}

impl Scroll {
    pub fn new(content_height: f32) -> Self {
        let mut scroll = Self::default();
        scroll.set_content_height(content_height);
        scroll
    }

    pub fn offset(&self) -> f32 {
        self.offset
    }

    pub fn max_offset(&self) -> f32 {
        (self.content_height - self.bounds.h).max(0.0)
    }

    pub fn set_content_height(&mut self, height: f32) {
        self.content_height = if height.is_finite() {
            height.max(0.0)
        } else {
            0.0
        };
        self.set_offset(self.offset);
    }

    /// Returns whether the visible range changed.
    pub fn set_offset(&mut self, offset: f32) -> bool {
        if offset.is_nan() {
            return false;
        }
        let offset = offset.clamp(0.0, self.max_offset());
        let changed = self.offset != offset;
        self.offset = offset;
        changed
    }

    /// Brings a content-local vertical range into view.
    pub fn reveal(&mut self, top: f32, height: f32) -> bool {
        let offset = if top < self.offset || height >= self.bounds.h {
            top
        } else {
            self.offset.max(top + height - self.bounds.h)
        };
        self.set_offset(offset)
    }

    pub fn paint_content(&self, p: &mut dyn Painter, paint: impl FnOnce(&mut dyn Painter, RectF)) {
        if self.bounds.w <= 0.0 || self.bounds.h <= 0.0 {
            return;
        }
        let content = RectF::new(
            self.bounds.x,
            self.bounds.y - self.offset,
            self.bounds.w,
            self.content_height,
        );
        p.push_clip_rounded(self.bounds, 0.0);
        paint(p, content);
        p.pop_clip();
    }
}

impl UiNode for Scroll {
    fn measure(&self, _p: &mut dyn Painter, max_width: f32) -> (f32, f32) {
        (max_width, self.content_height.min(192.0))
    }

    fn layout(&mut self, bounds: RectF) {
        self.bounds = bounds;
        self.set_offset(self.offset);
    }

    fn bounds(&self) -> RectF {
        self.bounds
    }

    fn paint(&self, p: &mut dyn Painter, theme: &Theme, visual: VisualState) {
        if self.max_offset() > 0.0 {
            let track = self.bounds.inset(spacing::XS);
            let thumb_width = track.w.min(spacing::XS);
            let thumb_height = (track.h * (self.bounds.h / self.content_height))
                .max(spacing::LG)
                .min(track.h);
            let y = track.y + (track.h - thumb_height) * (self.offset / self.max_offset());
            let thumb = RectF::new(track.right() - thumb_width, y, thumb_width, thumb_height);
            let color = mix(
                theme.border,
                theme.secondary_text,
                visual.hover.max(visual.pressed),
            );
            p.fill_rounded_rect(thumb, thumb_width / 2.0, &Brush::Solid(color));
        }
        focus_ring(p, self.bounds, theme, visual.focus);
    }

    fn focusable(&self) -> bool {
        self.max_offset() > 0.0
    }

    fn handle_input(&mut self, input: UiInput) -> InputResult {
        match input {
            UiInput::PointerDown(_) => InputResult::Handled,
            UiInput::Wheel { notches, .. } => {
                if self.set_offset(self.offset - notches * WHEEL_STEP) {
                    InputResult::Redraw
                } else {
                    InputResult::Ignored
                }
            }
            UiInput::KeyDown {
                key: Key::Named(key),
                modifiers,
                ..
            } if modifiers.is_empty() => {
                let offset = match key {
                    NamedKey::Up => self.offset - WHEEL_STEP,
                    NamedKey::Down => self.offset + WHEEL_STEP,
                    NamedKey::PageUp => self.offset - self.bounds.h,
                    NamedKey::PageDown => self.offset + self.bounds.h,
                    NamedKey::Home => 0.0,
                    NamedKey::End => self.max_offset(),
                    _ => return InputResult::Ignored,
                };
                if self.set_offset(offset) {
                    InputResult::Redraw
                } else {
                    InputResult::Handled
                }
            }
            _ => InputResult::Ignored,
        }
    }
}
