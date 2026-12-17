//! Clickable high-DPI vector preview cards for choosing `WidgetLauncherStyle`
//! in Settings -> General (`CompactBar` vs `FullWorkspace`).

use pinlet_core::config::WidgetLauncherStyle;

use crate::{
    kit::{visual::VisualState, InputResult, UiNode},
    theme::{radius, spacing},
    Brush, Color, Painter, PointF, RectF, TextAlign, TextStyle, Theme, UiCursor, UiInput,
};

pub(super) struct LauncherStyleCard {
    style: WidgetLauncherStyle,
    selected: bool,
    title: String,
    desc: String,
    bounds: RectF,
    clicked: bool,
}

impl LauncherStyleCard {
    pub fn new(style: WidgetLauncherStyle, selected: bool, title: &str, desc: &str) -> Self {
        Self {
            style,
            selected,
            title: title.to_owned(),
            desc: desc.to_owned(),
            bounds: RectF::default(),
            clicked: false,
        }
    }

    pub fn style(&self) -> WidgetLauncherStyle {
        self.style
    }

    pub fn set_selected(&mut self, selected: bool) {
        self.selected = selected;
    }

    pub fn set_copy(&mut self, title: &str, desc: &str) {
        if self.title != title {
            self.title.clear();
            self.title.push_str(title);
        }
        if self.desc != desc {
            self.desc.clear();
            self.desc.push_str(desc);
        }
    }

    pub fn take_clicked(&mut self) -> bool {
        std::mem::take(&mut self.clicked)
    }
}

impl UiNode for LauncherStyleCard {
    fn measure(&self, _p: &mut dyn Painter, max_width: f32) -> (f32, f32) {
        (max_width.min(260.0), 156.0)
    }

    fn layout(&mut self, bounds: RectF) {
        self.bounds = bounds;
    }

    fn bounds(&self) -> RectF {
        self.bounds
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

    fn paint(&self, p: &mut dyn Painter, theme: &Theme, visual: VisualState) {
        let b = self.bounds;
        if b.w <= 8.0 || b.h <= 8.0 {
            return;
        }
        let card_r = radius::MD;
        let base_fill = blend(
            blend(theme.control, theme.hover, visual.hover),
            theme.pressed,
            visual.pressed,
        );
        let fill = if self.selected {
            blend(base_fill, theme.accent, 0.08)
        } else {
            base_fill
        };
        p.fill_rounded_rect(b, card_r, &Brush::Solid(fill));

        let border_w = if self.selected { 2.0 } else { 1.0 };
        let border_color = if self.selected {
            theme.accent
        } else if visual.hover > 0.0 {
            blend(theme.border, theme.accent, 0.45 * visual.hover)
        } else {
            theme.border
        };
        p.stroke_rounded_rect(
            b.inset(border_w * 0.5),
            card_r,
            border_w,
            &Brush::Solid(border_color),
        );
        if visual.focus > 0.0 {
            p.stroke_rounded_rect(
                b.inset(1.5),
                card_r,
                2.0,
                &Brush::Solid(theme.accent.with_opacity(visual.focus * 0.7)),
            );
        }

        // Upper preview canvas (~54% of card height).
        let pad = 10.0;
        let preview_h = ((b.h - pad * 2.0) * 0.56).clamp(52.0, 94.0);
        let preview = RectF::new(b.x + pad, b.y + pad, (b.w - pad * 2.0).max(0.0), preview_h);
        paint_preview(p, preview, self.style, theme);

        // Selection radio / checkmark badge at top-right of preview.
        paint_check_badge(p, preview, self.selected, theme);

        // Lower half: title + wrapped description.
        let text_top = preview.bottom() + spacing::SM;
        let text_w = (b.w - pad * 2.0).max(0.0);
        let title_rect = RectF::new(b.x + pad, text_top, text_w, 18.0);
        p.draw_text(
            &self.title,
            title_rect,
            &TextStyle {
                size_dip: 13.0,
                weight: 600,
                color: if self.selected {
                    theme.accent
                } else {
                    theme.text
                },
                align: TextAlign::Left,
                wrap: false,
            },
        );
        let desc_top = title_rect.bottom() + 2.0;
        let desc_h = (b.bottom() - desc_top - 6.0).max(0.0);
        if desc_h >= 12.0 {
            p.draw_text(
                &self.desc,
                RectF::new(b.x + pad, desc_top, text_w, desc_h),
                &TextStyle {
                    size_dip: 11.0,
                    weight: 400,
                    color: theme.secondary_text,
                    align: TextAlign::Left,
                    wrap: true,
                },
            );
        }
    }
}

fn paint_preview(p: &mut dyn Painter, area: RectF, style: WidgetLauncherStyle, theme: &Theme) {
    if area.w <= 12.0 || area.h <= 12.0 {
        return;
    }
    let dark = theme.surface == Theme::dark().surface;
    let canvas_r = 6.0;
    p.push_clip_rounded(area, canvas_r);

    // Subtle desktop wallpaper gradient inside preview frame.
    let (bg_top, bg_bot) = if dark {
        (
            Color::from_rgb8(0x16, 0x19, 0x22),
            Color::from_rgb8(0x10, 0x12, 0x18),
        )
    } else {
        (
            Color::from_rgb8(0xE8, 0xEE, 0xF7),
            Color::from_rgb8(0xDC, 0xE3, 0xEE),
        )
    };
    p.fill_rect(
        area,
        &Brush::LinearGradient {
            from: PointF::new(area.x, area.y),
            to: PointF::new(area.right(), area.bottom()),
            stops: vec![(0.0, bg_top), (1.0, bg_bot)],
        },
    );

    // Subtle bottom taskbar strip & top-left desktop icon dots to evoke a real desktop.
    let taskbar_h = 5.0;
    let taskbar_col = if dark {
        Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.06,
        }
    } else {
        Color {
            r: 0.08,
            g: 0.11,
            b: 0.18,
            a: 0.08,
        }
    };
    p.fill_rect(
        RectF::new(area.x, area.bottom() - taskbar_h, area.w, taskbar_h),
        &Brush::Solid(taskbar_col),
    );
    let icon_col = if dark {
        Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.12,
        }
    } else {
        Color {
            r: 0.1,
            g: 0.15,
            b: 0.25,
            a: 0.14,
        }
    };
    for i in 0..2 {
        p.fill_rounded_rect(
            RectF::new(area.x + 7.0, area.y + 7.0 + i as f32 * 9.0, 5.5, 5.5),
            1.5,
            &Brush::Solid(icon_col),
        );
    }

    match style {
        WidgetLauncherStyle::CompactBar => paint_compact_bar_mini(p, area, theme, dark),
        WidgetLauncherStyle::FullWorkspace => paint_full_workspace_mini(p, area, theme),
    }

    p.pop_clip();
    p.stroke_rounded_rect(
        area.inset(0.5),
        canvas_r,
        1.0,
        &Brush::Solid(theme.border.with_opacity(0.65)),
    );
}

fn paint_compact_bar_mini(p: &mut dyn Painter, area: RectF, theme: &Theme, dark: bool) {
    let bar_w = (area.w * 0.78).min(168.0);
    let bar_h = 20.0;
    let bar = RectF::new(
        area.x + (area.w - bar_w) * 0.5,
        area.y + (area.h - 5.0 - bar_h) * 0.5,
        bar_w,
        bar_h,
    );
    let r = bar.h * 0.5;
    // Soft miniature drop shadow.
    p.fill_rounded_rect(
        RectF::new(bar.x - 1.5, bar.y + 2.5, bar.w + 3.0, bar.h + 1.5),
        r + 1.5,
        &Brush::Solid(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: if dark { 0.38 } else { 0.14 },
        }),
    );
    let (pill_bg, pill_border, hint_col) = if dark {
        (
            Color::from_rgb8(0x25, 0x28, 0x31),
            Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.22,
            },
            Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.28,
            },
        )
    } else {
        (
            Color::from_rgb8(0xFF, 0xFF, 0xFF),
            Color {
                r: 0.1,
                g: 0.14,
                b: 0.24,
                a: 0.18,
            },
            Color {
                r: 0.15,
                g: 0.18,
                b: 0.24,
                a: 0.24,
            },
        )
    };
    p.fill_rounded_rect(bar, r, &Brush::Solid(pill_bg));
    p.stroke_rounded_rect(bar.inset(0.5), r, 1.0, &Brush::Solid(pill_border));

    // Left circular Pinlet brand badge.
    let cy = bar.y + bar.h * 0.5;
    p.fill_ellipse(
        PointF::new(bar.x + 10.0, cy),
        5.5,
        5.5,
        &Brush::Solid(theme.accent),
    );
    p.fill_ellipse(
        PointF::new(bar.x + 10.0, cy),
        2.0,
        2.0,
        &Brush::Solid(Color::from_rgb8(255, 255, 255)),
    );

    // Center rounded input placeholder strip.
    let line_x = bar.x + 21.0;
    let line_w = (bar.w - 44.0).max(20.0);
    p.fill_rounded_rect(
        RectF::new(line_x, cy - 2.0, line_w * 0.62, 4.0),
        2.0,
        &Brush::Solid(hint_col),
    );

    // Right accent submit circle.
    p.fill_ellipse(
        PointF::new(bar.right() - 10.0, cy),
        5.0,
        5.0,
        &Brush::Solid(theme.accent),
    );
}

fn paint_full_workspace_mini(p: &mut dyn Painter, area: RectF, theme: &Theme) {
    let win_w = (area.w * 0.84).min(188.0);
    let win_h = (area.h * 0.80).max(38.0);
    let win = RectF::new(
        area.x + (area.w - win_w) * 0.5,
        area.y + (area.h - 4.0 - win_h) * 0.5,
        win_w,
        win_h,
    );
    // Dark workbench frame.
    p.fill_rounded_rect(win, 5.0, &Brush::Solid(Color::from_rgb8(0x18, 0x19, 0x1C)));
    p.stroke_rounded_rect(
        win.inset(0.5),
        5.0,
        1.0,
        &Brush::Solid(Color::from_rgb8(0x3B, 0x3E, 0x47)),
    );

    // Top-right mini action pills only (Select region + Cancel, hidden address bar).
    let btn_y = win.y + 4.5;
    p.fill_rounded_rect(
        RectF::new(win.right() - 16.0, btn_y, 11.0, 5.0),
        2.0,
        &Brush::Solid(Color::from_rgb8(0x35, 0x38, 0x40)),
    );
    p.fill_rounded_rect(
        RectF::new(win.right() - 36.0, btn_y, 17.0, 5.0),
        2.0,
        &Brush::Solid(theme.accent.with_opacity(0.6)),
    );

    // Centered white "Pinlet" wordmark.
    let brand_y = win.y + win.h * 0.24;
    p.draw_text(
        "Pinlet",
        RectF::new(win.x, brand_y, win.w, 15.0),
        &TextStyle {
            size_dip: 11.0,
            weight: 700,
            color: Color::from_rgb8(255, 255, 255),
            align: TextAlign::Center,
            wrap: false,
        },
    );

    // Centered pill search input + blue submit circle.
    let box_w = win.w * 0.68;
    let box_h = 13.0;
    let sbox = RectF::new(win.x + (win.w - box_w) * 0.5, brand_y + 16.5, box_w, box_h);
    let r = box_h * 0.5;
    p.fill_rounded_rect(sbox, r, &Brush::Solid(Color::from_rgb8(0x28, 0x2B, 0x33)));
    p.stroke_rounded_rect(
        sbox.inset(0.5),
        r,
        0.8,
        &Brush::Solid(Color::from_rgb8(0x46, 0x4A, 0x56)),
    );
    let scy = sbox.y + sbox.h * 0.5;
    p.fill_rounded_rect(
        RectF::new(sbox.x + 6.0, scy - 1.5, (box_w * 0.48).max(14.0), 3.0),
        1.5,
        &Brush::Solid(Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.26,
        }),
    );
    p.fill_ellipse(
        PointF::new(sbox.right() - 6.5, scy),
        4.2,
        4.2,
        &Brush::Solid(Color::from_rgb8(0x4C, 0x8D, 0xFF)),
    );
}

fn paint_check_badge(p: &mut dyn Painter, preview: RectF, selected: bool, theme: &Theme) {
    let cx = preview.right() - 12.0;
    let cy = preview.y + 12.0;
    let r = 8.0;
    if selected {
        p.fill_ellipse(PointF::new(cx, cy), r, r, &Brush::Solid(theme.accent));
        let check = Brush::Solid(theme.on_accent);
        p.stroke_line(
            PointF::new(cx - 3.4, cy + 0.2),
            PointF::new(cx - 0.8, cy + 2.8),
            1.8,
            &check,
        );
        p.stroke_line(
            PointF::new(cx - 0.8, cy + 2.8),
            PointF::new(cx + 3.6, cy - 2.4),
            1.8,
            &check,
        );
    } else {
        p.fill_ellipse(
            PointF::new(cx, cy),
            r,
            r,
            &Brush::Solid(theme.surface.with_opacity(0.75)),
        );
        p.stroke_rounded_rect(
            RectF::new(cx - r, cy - r, r * 2.0, r * 2.0),
            r,
            1.2,
            &Brush::Solid(theme.border),
        );
    }
}

fn blend(a: Color, b: Color, t: f32) -> Color {
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    Color {
        r: lerp(a.r, b.r),
        g: lerp(a.g, b.g),
        b: lerp(a.b, b.b),
        a: lerp(a.a, b.a),
    }
}
