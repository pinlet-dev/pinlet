use crate::{theme::spacing, Brush, Color, Easing, Painter, RectF, TextAlign, TextStyle, Theme};

const TWEEN_MS: u64 = 120;
pub(super) const CONTROL_HEIGHT: f32 = 32.0;
pub(super) const LINE_HEIGHT: f32 = 20.0;

/// Eased weights in 0..=1 used by controls when painting interaction states.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct VisualState {
    pub hover: f32,
    pub pressed: f32,
    pub focus: f32,
}

#[derive(Default)]
pub(super) struct Tweens {
    hover: Tween,
    pressed: Tween,
    focus: Tween,
}

impl Tweens {
    pub fn finish(&mut self) {
        for tween in [&mut self.hover, &mut self.pressed, &mut self.focus] {
            tween.from = tween.to;
        }
    }

    pub fn retarget(&mut self, now_ms: u64, hover: bool, pressed: bool, focus: bool) -> bool {
        self.hover.retarget(now_ms, hover)
            | self.pressed.retarget(now_ms, pressed)
            | self.focus.retarget(now_ms, focus)
    }

    pub fn sample(&self, now_ms: u64) -> VisualState {
        VisualState {
            hover: self.hover.sample(now_ms),
            pressed: self.pressed.sample(now_ms),
            focus: self.focus.sample(now_ms),
        }
    }

    pub fn is_running(&self, now_ms: u64) -> bool {
        [&self.hover, &self.pressed, &self.focus]
            .into_iter()
            .any(|tween| tween.is_running(now_ms))
    }

    pub fn is_inactive(&self, now_ms: u64) -> bool {
        self.hover.to == 0.0
            && self.pressed.to == 0.0
            && self.focus.to == 0.0
            && !self.is_running(now_ms)
    }
}

#[derive(Default)]
struct Tween {
    from: f32,
    to: f32,
    start_ms: u64,
}

impl Tween {
    fn is_running(&self, now_ms: u64) -> bool {
        self.from != self.to && now_ms - self.start_ms < TWEEN_MS
    }

    fn sample(&self, now_ms: u64) -> f32 {
        if !self.is_running(now_ms) {
            return self.to;
        }
        let t = Easing::EaseOutCubic.sample((now_ms - self.start_ms) as f32 / TWEEN_MS as f32);
        self.from + (self.to - self.from) * t
    }

    fn retarget(&mut self, now_ms: u64, target: bool) -> bool {
        let to = if target { 1.0 } else { 0.0 };
        if self.to == to {
            return false;
        }
        self.from = self.sample(now_ms);
        self.to = to;
        self.start_ms = now_ms;
        true
    }
}

pub(super) fn mix(from: Color, to: Color, t: f32) -> Color {
    let blend = |a, b| a + (b - a) * t;
    Color {
        r: blend(from.r, to.r),
        g: blend(from.g, to.g),
        b: blend(from.b, to.b),
        a: blend(from.a, to.a),
    }
}

pub(crate) fn body_style(color: Color, align: TextAlign) -> TextStyle {
    TextStyle {
        size_dip: 14.0,
        weight: 400,
        color,
        align,
        wrap: false,
    }
}

pub(super) fn text_width(p: &mut dyn Painter, label: &str, max_width: f32) -> f32 {
    p.measure_text(
        label,
        max_width,
        &body_style(Color::TRANSPARENT, TextAlign::Left),
    )
    .0
}

pub(crate) fn centered_line(bounds: RectF) -> RectF {
    let height = bounds.h.min(LINE_HEIGHT);
    RectF::new(
        bounds.x,
        bounds.y + (bounds.h - height) / 2.0,
        bounds.w,
        height,
    )
}

pub(super) fn control_width(p: &mut dyn Painter, label: &str, max_width: f32) -> f32 {
    let padding = 2.0 * spacing::MD;
    (text_width(p, label, (max_width - padding).max(0.0)) + padding).min(max_width)
}

pub(crate) fn paint_frame(p: &mut dyn Painter, bounds: RectF, theme: &Theme, visual: VisualState) {
    let fill = mix(
        mix(theme.control, theme.hover, visual.hover),
        theme.pressed,
        visual.pressed,
    );
    p.fill_rounded_rect(bounds, theme.corner_radius, &Brush::Solid(fill));
    p.stroke_rounded_rect(
        bounds.inset(0.5),
        theme.corner_radius,
        1.0,
        &Brush::Solid(theme.border),
    );
    focus_ring(p, bounds, theme, visual.focus);
}

pub(super) fn focus_ring(p: &mut dyn Painter, bounds: RectF, theme: &Theme, focus: f32) {
    if focus > 0.0 {
        p.stroke_rounded_rect(
            bounds.inset(1.0),
            theme.corner_radius,
            2.0,
            &Brush::Solid(theme.accent.with_opacity(focus)),
        );
    }
}
