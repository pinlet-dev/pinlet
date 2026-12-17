//! Circular `?` help icons and hover explanation cards for Settings pages.

use crate::{
    kit::visual::body_style, theme::radius, Brush, Color, Painter, PointF, RectF, TextAlign,
    TextStyle, Theme,
};

/// Logical diameter (DIPs) of the circular `?` badge drawn beside a setting label.
pub(crate) const HELP_ICON_DIAMETER: f32 = 16.0;
/// Horizontal spacing (DIPs) between the end of the label text and the `?` icon.
pub(crate) const HELP_ICON_GAP: f32 = 6.0;
/// Maximum logical width (DIPs) of the hover explanation card.
pub(crate) const TOOLTIP_MAX_WIDTH: f32 = 260.0;

const TOOLTIP_GAP: f32 = 8.0;
const TOOLTIP_EDGE_MARGIN: f32 = 10.0;
const TOOLTIP_PAD_X: f32 = 12.0;
const TOOLTIP_PAD_Y: f32 = 9.0;
const TOOLTIP_FONT_SIZE: f32 = 12.5;
const ICON_FONT_SIZE: f32 = 11.0;

/// Active hover target resolved for tooltip card rendering.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct HelpTarget {
    pub icon_rect: RectF,
    pub text: &'static str,
}

/// Retained layout and text measurement state for a single label + `?` help badge.
#[derive(Copy, Clone, Debug)]
pub(crate) struct HelpSlot {
    label: &'static str,
    tooltip: &'static str,
    label_box: RectF,
    measured_label_w: Option<f32>,
}

impl HelpSlot {
    pub fn new(label: &'static str, tooltip: &'static str) -> Self {
        Self {
            label,
            tooltip,
            label_box: RectF::default(),
            measured_label_w: None,
        }
    }

    pub fn set_copy(&mut self, label: &'static str, tooltip: &'static str) {
        if self.label != label {
            self.label = label;
            self.measured_label_w = None;
        }
        self.tooltip = tooltip;
    }

    pub fn layout(&mut self, label_box: RectF) {
        if (self.label_box.w - label_box.w).abs() > 0.5 {
            self.measured_label_w = None;
        }
        self.label_box = label_box;
    }

    pub fn text_max_width(&self) -> f32 {
        (self.label_box.w - HELP_ICON_GAP - HELP_ICON_DIAMETER).max(0.0)
    }

    pub fn icon_rect(&self) -> RectF {
        let max_text_w = self.text_max_width();
        let text_w = self
            .measured_label_w
            .unwrap_or_else(|| estimate_label_width(self.label, max_text_w));
        compute_icon_rect(self.label_box, text_w)
    }

    pub fn target(&self) -> HelpTarget {
        HelpTarget {
            icon_rect: self.icon_rect(),
            text: self.tooltip,
        }
    }

    /// Paints the setting label and its trailing circular `?` badge, caching exact DirectWrite width.
    pub fn paint_label_and_icon(&mut self, p: &mut dyn Painter, theme: &Theme, hovered: bool) {
        if self.label_box.w <= 0.0 || self.label_box.h <= 0.0 {
            return;
        }
        let max_text_w = self.text_max_width();
        let label_style = TextStyle {
            wrap: true,
            ..body_style(theme.text, TextAlign::Left)
        };
        let (measured_w, measured_h) = if max_text_w > 0.0 {
            p.measure_text(self.label, max_text_w, &label_style)
        } else {
            (0.0, 0.0)
        };
        let clamped_w = measured_w.min(max_text_w);
        self.measured_label_w = Some(clamped_w);

        if max_text_w > 0.0 {
            let label_h = measured_h.min(self.label_box.h);
            let label_y = self.label_box.y + (self.label_box.h - label_h) * 0.5;
            p.draw_text(
                self.label,
                RectF::new(self.label_box.x, label_y, max_text_w, label_h),
                &label_style,
            );
        }

        let icon = compute_icon_rect(self.label_box, clamped_w);
        paint_help_icon(p, icon, theme, hovered);
    }
}

/// Computes the 16×16 DIP bounding rect of the circular `?` badge placed `6px` after the label text.
pub(crate) fn compute_icon_rect(label_box: RectF, measured_text_w: f32) -> RectF {
    let max_text_w = (label_box.w - HELP_ICON_GAP - HELP_ICON_DIAMETER).max(0.0);
    let clamped_text_w = measured_text_w.clamp(0.0, max_text_w);
    let x = if label_box.w >= HELP_ICON_DIAMETER {
        (label_box.x + clamped_text_w + HELP_ICON_GAP).min(label_box.right() - HELP_ICON_DIAMETER)
    } else {
        label_box.x
    };
    let y = label_box.y + (label_box.h - HELP_ICON_DIAMETER) * 0.5;
    RectF::new(x, y, HELP_ICON_DIAMETER, HELP_ICON_DIAMETER)
}

/// Circular hit test matching the rendered `?` badge.
pub(crate) fn hit_test_help_icon(icon_rect: RectF, point: PointF) -> bool {
    if icon_rect.w <= 0.0 || icon_rect.h <= 0.0 {
        return false;
    }
    let cx = icon_rect.x + icon_rect.w * 0.5;
    let cy = icon_rect.y + icon_rect.h * 0.5;
    let radius = icon_rect.w.min(icon_rect.h) * 0.5;
    let dx = point.x - cx;
    let dy = point.y - cy;
    dx * dx + dy * dy <= radius * radius
}

/// Places a tooltip card beside `anchor` while preventing clipping against the window's right and bottom edges.
pub(crate) fn place_tooltip_card(anchor: RectF, card_w: f32, card_h: f32, window: RectF) -> RectF {
    let margin = TOOLTIP_EDGE_MARGIN;
    let gap = TOOLTIP_GAP;
    let min_x = window.x + margin;
    let min_y = window.y + margin;
    let max_x = (window.right() - margin - card_w).max(min_x);
    let max_y = (window.bottom() - margin - card_h).max(min_y);

    let right_x = anchor.right() + gap;
    let (x, y) = if right_x + card_w <= window.right() - margin {
        let preferred_y = anchor.y - 6.0;
        (right_x.clamp(min_x, max_x), preferred_y.clamp(min_y, max_y))
    } else {
        let below_y = anchor.bottom() + gap;
        let y = if below_y + card_h <= window.bottom() - margin {
            below_y
        } else {
            anchor.y - gap - card_h
        };
        (anchor.x.clamp(min_x, max_x), y.clamp(min_y, max_y))
    };

    RectF::new(x, y, card_w, card_h)
}

/// Paints the circular `?` badge with accent highlight when hovered.
pub(crate) fn paint_help_icon(p: &mut dyn Painter, icon: RectF, theme: &Theme, hovered: bool) {
    let radius = icon.w.min(icon.h) * 0.5;
    let (border_color, glyph_color, stroke_w) = if hovered {
        p.fill_rounded_rect(icon, radius, &Brush::Solid(theme.accent.with_opacity(0.14)));
        (theme.accent, theme.accent, 1.25)
    } else {
        (
            theme.secondary_text.with_opacity(0.65),
            theme.secondary_text,
            1.15,
        )
    };
    p.stroke_rounded_rect(
        icon.inset(0.6),
        (radius - 0.6).max(0.0),
        stroke_w,
        &Brush::Solid(border_color),
    );
    let style = TextStyle {
        size_dip: ICON_FONT_SIZE,
        weight: 600,
        color: glyph_color,
        align: TextAlign::Center,
        wrap: false,
    };
    let (_, qh) = p.measure_text("?", icon.w, &style);
    let qh = qh.min(icon.h);
    let glyph_rect = RectF::new(icon.x, icon.y + (icon.h - qh) * 0.5, icon.w, qh);
    p.draw_text("?", glyph_rect, &style);
}

/// Renders the elevated rounded hover tooltip card with soft shadow, crisp border, and wrapped text.
pub(crate) fn paint_tooltip_card(
    p: &mut dyn Painter,
    target: HelpTarget,
    window: RectF,
    theme: &Theme,
) -> RectF {
    let max_card_w = TOOLTIP_MAX_WIDTH.min((window.w - 2.0 * TOOLTIP_EDGE_MARGIN).max(80.0));
    let max_text_w = (max_card_w - 2.0 * TOOLTIP_PAD_X).max(40.0);
    let style = TextStyle {
        size_dip: TOOLTIP_FONT_SIZE,
        weight: 400,
        color: theme.text,
        align: TextAlign::Left,
        wrap: true,
    };
    let (measured_w, measured_h) = p.measure_text(target.text, max_text_w, &style);
    let text_w = (measured_w.ceil() + 2.0).min(max_text_w);
    let text_h = measured_h.ceil().max(TOOLTIP_FONT_SIZE * 1.25);
    let card_w = (text_w + 2.0 * TOOLTIP_PAD_X).min(max_card_w);
    let card_h = text_h + 2.0 * TOOLTIP_PAD_Y;
    let card = place_tooltip_card(target.icon_rect, card_w, card_h, window);

    let dark = theme.surface == Theme::dark().surface;
    let shadow_layers = if dark {
        [
            (0.0, 4.0, 3.0, 0.22),
            (0.0, 2.0, 1.5, 0.26),
            (0.0, 1.0, 0.5, 0.18),
        ]
    } else {
        [
            (0.0, 4.0, 3.0, 0.06),
            (0.0, 2.0, 1.5, 0.09),
            (0.0, 1.0, 0.5, 0.06),
        ]
    };
    let shadow = Color::from_rgb8(0x00, 0x00, 0x00);
    for (dx, dy, expand, alpha) in shadow_layers {
        let shadow_rect = RectF::new(
            card.x + dx - expand,
            card.y + dy - expand,
            card.w + 2.0 * expand,
            card.h + 2.0 * expand,
        );
        p.fill_rounded_rect(
            shadow_rect,
            radius::SM + expand,
            &Brush::Solid(shadow.with_opacity(alpha)),
        );
    }

    let bg = if dark {
        Color::from_rgb8(0x2d, 0x30, 0x36)
    } else {
        Color::from_rgb8(0xff, 0xff, 0xff)
    };
    let border = if dark {
        Color::from_rgb8(0x55, 0x59, 0x62)
    } else {
        theme.border
    };

    p.fill_rounded_rect(card, radius::SM, &Brush::Solid(bg));
    p.stroke_rounded_rect(card.inset(0.5), radius::SM, 1.0, &Brush::Solid(border));

    let text_rect = RectF::new(
        card.x + TOOLTIP_PAD_X,
        card.y + TOOLTIP_PAD_Y,
        (card.w - 2.0 * TOOLTIP_PAD_X).max(0.0),
        (card.h - 2.0 * TOOLTIP_PAD_Y).max(0.0),
    );
    p.draw_text(target.text, text_rect, &style);
    card
}

fn estimate_label_width(label: &str, max_width: f32) -> f32 {
    let estimated: f32 = label
        .chars()
        .map(|ch| if ch.is_ascii() { 7.5 } else { 14.0 })
        .sum();
    estimated.min(max_width.max(0.0))
}
