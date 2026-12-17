//! Shared Direct2D rendering helpers for OCR selection highlights, the cursor color-picker tag,
//! and in-overlay copy toast pills.

use pinlet_core::{
    geometry::{PhysPoint, PhysSize, ScreenRect},
    ocr::{format_hex_color, format_rgb_color},
    selection::{place_hud, HUD_GAP_DIP},
};
use pinlet_ui::{Brush, Color, Painter, RectF, TextAlign, TextStyle};

/// Semi-transparent Windows blue highlight (`rgba(0, 120, 215, 0.35)`) over selected OCR words.
pub(super) const OCR_HIGHLIGHT_COLOR: Color = Color {
    r: 0.0,
    g: 120.0 / 255.0,
    b: 215.0 / 255.0,
    a: 0.35,
};

const LOUPE_GRID: i32 = 7;
const LOUPE_HALF: i32 = LOUPE_GRID / 2;
const LOUPE_CELL_DIP: f32 = 5.0;
const LOUPE_SIZE_DIP: f32 = LOUPE_GRID as f32 * LOUPE_CELL_DIP;
const CARD_W_DIP: f32 = 188.0;
const CARD_H_DIP: f32 = 54.0;
const CARD_STACK_GAP_DIP: f32 = 6.0;

/// Draws semi-transparent blue highlight rectangles over selected OCR words in DIP space.
pub(super) fn draw_ocr_highlights(painter: &mut dyn Painter, rects_dip: &[RectF]) {
    if rects_dip.is_empty() {
        return;
    }
    let brush = Brush::Solid(OCR_HIGHLIGHT_COLOR);
    for &rect in rects_dip {
        if rect.w > 0.0 && rect.h > 0.0 {
            painter.fill_rounded_rect(rect, 2.0, &brush);
        }
    }
}

/// Renders a compact color-picker floating tag near `cursor_phys`, auto-avoiding monitor edges
/// and an optional `avoid_phys` rectangle (such as the selection coordinate HUD).
///
/// `sample_offset(dx, dy)` returns the RGB pixel at `(center_img_x + dx, center_img_y + dy)`.
pub(super) fn draw_color_picker_tag(
    painter: &mut dyn Painter,
    monitor: ScreenRect,
    cursor_phys: PhysPoint,
    avoid_phys: Option<ScreenRect>,
    sample_offset: impl Fn(i32, i32) -> Option<(u8, u8, u8)>,
) {
    let Some((r, g, b)) = sample_offset(0, 0) else {
        return;
    };
    let scale = painter.dpi_scale();
    let size_phys = PhysSize::new(
        (CARD_W_DIP * scale).ceil().max(1.0) as u32,
        (CARD_H_DIP * scale).ceil().max(1.0) as u32,
    );
    let gap_phys = (HUD_GAP_DIP as f32 * scale).round() as u32;
    let stack_gap_phys = (CARD_STACK_GAP_DIP * scale).round() as i32;
    let phys_rect = place_picker_card(
        cursor_phys,
        size_phys,
        &monitor,
        gap_phys,
        avoid_phys,
        stack_gap_phys,
    );
    let local = phys_rect.to_local(monitor.origin());
    let bounds = RectF::new(
        local.x as f32 / scale,
        local.y as f32 / scale,
        local.w as f32 / scale,
        local.h as f32 / scale,
    );

    // Card background & crisp border.
    painter.fill_rounded_rect(
        bounds,
        9.0,
        &Brush::Solid(Color {
            r: 0.07,
            g: 0.08,
            b: 0.11,
            a: 0.92,
        }),
    );
    painter.stroke_rounded_rect(
        bounds.inset(0.5),
        9.0,
        1.0,
        &Brush::Solid(Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.18,
        }),
    );

    // 7x7 magnified pixel block with center pixel crosshair.
    let loupe_x = bounds.x + 9.0;
    let loupe_y = bounds.y + (bounds.h - LOUPE_SIZE_DIP) * 0.5;
    let loupe_rect = RectF::new(loupe_x, loupe_y, LOUPE_SIZE_DIP, LOUPE_SIZE_DIP);
    painter.push_clip_rounded(loupe_rect, 5.0);
    for dy in -LOUPE_HALF..=LOUPE_HALF {
        for dx in -LOUPE_HALF..=LOUPE_HALF {
            let (pr, pg, pb) = sample_offset(dx, dy).unwrap_or((18, 20, 26));
            let cell = RectF::new(
                loupe_x + (dx + LOUPE_HALF) as f32 * LOUPE_CELL_DIP,
                loupe_y + (dy + LOUPE_HALF) as f32 * LOUPE_CELL_DIP,
                LOUPE_CELL_DIP + 0.25,
                LOUPE_CELL_DIP + 0.25,
            );
            painter.fill_rect(cell, &Brush::Solid(Color::from_rgb8(pr, pg, pb)));
        }
    }
    painter.pop_clip();
    painter.stroke_rounded_rect(
        loupe_rect,
        5.0,
        1.0,
        &Brush::Solid(Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.35,
        }),
    );
    let center_cell = RectF::new(
        loupe_x + LOUPE_HALF as f32 * LOUPE_CELL_DIP,
        loupe_y + LOUPE_HALF as f32 * LOUPE_CELL_DIP,
        LOUPE_CELL_DIP,
        LOUPE_CELL_DIP,
    );
    painter.stroke_rounded_rect(
        RectF::new(
            center_cell.x - 1.0,
            center_cell.y - 1.0,
            center_cell.w + 2.0,
            center_cell.h + 2.0,
        ),
        1.0,
        1.2,
        &Brush::Solid(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.85,
        }),
    );
    painter.stroke_rounded_rect(
        center_cell,
        0.5,
        1.0,
        &Brush::Solid(Color::from_rgb8(255, 255, 255)),
    );

    // Right column: swatch dot + #RRGGBB on row 1, RGB values on row 2.
    let text_x = loupe_x + LOUPE_SIZE_DIP + 10.0;
    let swatch = RectF::new(text_x, bounds.y + 11.5, 11.0, 11.0);
    painter.fill_rounded_rect(swatch, 3.0, &Brush::Solid(Color::from_rgb8(r, g, b)));
    painter.stroke_rounded_rect(
        swatch,
        3.0,
        0.8,
        &Brush::Solid(Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.45,
        }),
    );

    let hex = format_hex_color(r, g, b);
    let rgb = format!("RGB {}", format_rgb_color(r, g, b));
    let hex_style = TextStyle {
        size_dip: 12.5,
        weight: 600,
        color: Color::from_rgb8(255, 255, 255),
        align: TextAlign::Left,
        wrap: false,
    };
    let rgb_style = TextStyle {
        size_dip: 10.5,
        weight: 400,
        color: Color {
            r: 0.72,
            g: 0.77,
            b: 0.85,
            a: 1.0,
        },
        align: TextAlign::Left,
        wrap: false,
    };
    let hex_w = (bounds.right() - (text_x + 16.0) - 8.0).max(0.0);
    painter.draw_text(
        &hex,
        RectF::new(text_x + 16.0, bounds.y + 9.0, hex_w, 18.0),
        &hex_style,
    );
    let rgb_w = (bounds.right() - text_x - 8.0).max(0.0);
    painter.draw_text(
        &rgb,
        RectF::new(text_x, bounds.y + 29.0, rgb_w, 16.0),
        &rgb_style,
    );
}

/// Draws a centered lightweight toast pill directly on top of a frozen overlay canvas.
pub(super) fn draw_overlay_toast_pill(
    painter: &mut dyn Painter,
    win_w_dip: f32,
    top_dip: f32,
    text: &str,
) {
    let label = format!("✓  {text}");
    let style = TextStyle {
        size_dip: 12.5,
        weight: 600,
        color: Color::from_rgb8(255, 255, 255),
        align: TextAlign::Center,
        wrap: false,
    };
    let (tw, th) = painter.measure_text(&label, (win_w_dip - 48.0).max(80.0), &style);
    let pad_x = 14.0;
    let pad_y = 7.0;
    let w = (tw + pad_x * 2.0).max(96.0);
    let h = th + pad_y * 2.0;
    let rect = RectF::new(((win_w_dip - w) * 0.5).max(8.0), top_dip, w, h);

    painter.fill_rounded_rect(
        rect,
        h * 0.5,
        &Brush::Solid(Color {
            r: 0.07,
            g: 0.10,
            b: 0.14,
            a: 0.94,
        }),
    );
    painter.stroke_rounded_rect(
        rect.inset(0.5),
        h * 0.5,
        1.0,
        &Brush::Solid(Color {
            r: 0.18,
            g: 0.78,
            b: 0.52,
            a: 0.65,
        }),
    );
    painter.draw_text(
        &label,
        RectF::new(rect.x, rect.y + pad_y, rect.w, th),
        &style,
    );
}

fn place_picker_card(
    cursor: PhysPoint,
    size: PhysSize,
    monitor: &ScreenRect,
    gap: u32,
    avoid: Option<ScreenRect>,
    stack_gap: i32,
) -> ScreenRect {
    let Some(hud) = avoid else {
        return place_hud(cursor, size, monitor, gap);
    };
    let below_y = hud.bottom() + i64::from(stack_gap);
    if below_y + i64::from(size.h) <= monitor.bottom() {
        return ScreenRect::new(hud.x, below_y as i32, size.w, size.h).clamp_inside(monitor);
    }
    let above_y = i64::from(hud.y) - i64::from(stack_gap) - i64::from(size.h);
    if above_y >= i64::from(monitor.y) {
        return ScreenRect::new(hud.x, above_y as i32, size.w, size.h).clamp_inside(monitor);
    }
    place_hud(cursor, size, monitor, gap)
}
