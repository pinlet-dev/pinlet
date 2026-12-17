//! Direct2D vector rendering & layout geometry for the Spotlight-style floating capsule
//! search bar (`WidgetLauncherStyle::CompactBar`).

use pinlet_ui::{Brush, Color, Painter, PointF, RectF};
use windows::core::Result;

use crate::gfx::WindowSurface;

pub(super) const BAR_WIDTH_DIP: f32 = 640.0;
pub(super) const BAR_HEIGHT_DIP: f32 = 56.0;
pub(super) const SHADOW_PAD_DIP: f32 = 18.0;
pub(super) const ICON_SIZE_DIP: f32 = 36.0;
pub(super) const SUBMIT_SIZE_DIP: f32 = 36.0;

pub(super) fn capsule_rect(bar_w_dip: f32) -> RectF {
    RectF::new(SHADOW_PAD_DIP, SHADOW_PAD_DIP, bar_w_dip, BAR_HEIGHT_DIP)
}

pub(super) fn submit_rect(bar_w_dip: f32) -> RectF {
    let bar = capsule_rect(bar_w_dip);
    RectF::new(
        bar.right() - 10.0 - SUBMIT_SIZE_DIP,
        bar.y + (bar.h - SUBMIT_SIZE_DIP) * 0.5,
        SUBMIT_SIZE_DIP,
        SUBMIT_SIZE_DIP,
    )
}

pub(super) fn render_capsule(
    surface: &mut WindowSurface,
    bar_w_dip: f32,
    scale: f32,
    dark_mode: bool,
    accent: [u8; 3],
    hover_submit: bool,
) -> Result<()> {
    let bar = capsule_rect(bar_w_dip);
    let radius = bar.h * 0.5;
    let accent = Color::from_rgb8(accent[0], accent[1], accent[2]);
    let mut draw = surface.begin_draw()?;
    let mut p = draw.painter();
    p.clear(Color::TRANSPARENT);

    // Layered soft drop shadow underneath the pill capsule.
    let shadow_base = if dark_mode { 0.0 } else { 0.06 };
    let shadow_layers: [(f32, f32, f32); 5] = if dark_mode {
        [
            (10.0, 6.0, 0.05),
            (7.5, 4.5, 0.08),
            (5.0, 3.0, 0.12),
            (2.5, 2.0, 0.16),
            (1.0, 1.0, 0.20),
        ]
    } else {
        [
            (10.0, 5.0, 0.03),
            (7.0, 3.5, 0.05),
            (4.5, 2.5, 0.07),
            (2.0, 1.5, 0.09),
            (0.8, 0.8, 0.10),
        ]
    };
    for (spread, dy, alpha) in shadow_layers {
        let r = RectF::new(
            bar.x - spread,
            bar.y - spread * 0.4 + dy,
            bar.w + spread * 2.0,
            bar.h + spread * 1.4,
        );
        p.fill_rounded_rect(
            r,
            radius + spread * 0.5,
            &Brush::Solid(Color {
                r: shadow_base,
                g: shadow_base,
                b: shadow_base * 1.6,
                a: alpha,
            }),
        );
    }

    // Capsule body fill + crisp 1px outer border.
    let (bg, border) = if dark_mode {
        (
            Color::from_rgb8(0x1E, 0x20, 0x25),
            Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.14,
            },
        )
    } else {
        (
            Color::from_rgb8(0xFA, 0xFA, 0xFC),
            Color {
                r: 0.06,
                g: 0.09,
                b: 0.16,
                a: 0.14,
            },
        )
    };
    p.fill_rounded_rect(bar, radius, &Brush::Solid(bg));
    let line = (1.0 / scale).max(0.5);
    p.stroke_rounded_rect(bar.inset(line * 0.5), radius, line, &Brush::Solid(border));

    // Left Pinlet brand icon badge.
    let icon = RectF::new(
        bar.x + 11.0,
        bar.y + (bar.h - ICON_SIZE_DIP) * 0.5,
        ICON_SIZE_DIP,
        ICON_SIZE_DIP,
    );
    let badge_brush = Brush::LinearGradient {
        from: PointF::new(icon.x, icon.y),
        to: PointF::new(icon.right(), icon.bottom()),
        stops: vec![
            (
                0.0,
                Color {
                    r: (accent.r + 0.16).min(1.0),
                    g: (accent.g + 0.12).min(1.0),
                    b: (accent.b + 0.08).min(1.0),
                    a: 1.0,
                },
            ),
            (1.0, accent),
        ],
    };
    p.fill_rounded_rect(icon, ICON_SIZE_DIP * 0.5, &badge_brush);
    let cx = icon.x + icon.w * 0.5;
    let cy = icon.y + icon.h * 0.44;
    let white = Brush::Solid(Color::from_rgb8(255, 255, 255));
    p.fill_ellipse(PointF::new(cx, cy), 5.5, 5.5, &white);
    p.fill_ellipse(PointF::new(cx, cy), 2.3, 2.3, &Brush::Solid(accent));
    p.stroke_line(
        PointF::new(cx, cy + 4.5),
        PointF::new(cx, icon.bottom() - 7.5),
        2.2,
        &white,
    );

    // Right circular submit arrow pill.
    let submit = submit_rect(bar_w_dip);
    let submit_color = if hover_submit {
        accent
    } else {
        Color { a: 0.88, ..accent }
    };
    p.fill_rounded_rect(submit, SUBMIT_SIZE_DIP * 0.5, &Brush::Solid(submit_color));
    let scx = submit.x + submit.w * 0.5;
    let scy = submit.y + submit.h * 0.5;
    p.stroke_line(
        PointF::new(scx - 5.5, scy),
        PointF::new(scx + 5.0, scy),
        2.0,
        &white,
    );
    p.stroke_line(
        PointF::new(scx + 1.0, scy - 4.5),
        PointF::new(scx + 5.5, scy),
        2.0,
        &white,
    );
    p.stroke_line(
        PointF::new(scx + 1.0, scy + 4.5),
        PointF::new(scx + 5.5, scy),
        2.0,
        &white,
    );

    p.finish()?;
    draw.end_draw()?;
    surface.present()
}
