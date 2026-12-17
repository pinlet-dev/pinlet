use pinlet_core::{
    geometry::{PhysPoint, ScreenRect},
    web::picker::{PickerGeometry, PickerPhase},
};
use pinlet_ui::{Brush, Color, Painter, RectF, TextAlign, TextStyle};
use windows::core::Result;

use crate::gfx::WindowSurface;

pub(super) const TOOLBAR_HEIGHT_DIP: f32 = 46.0;
pub(super) const WORKBENCH_CORNER_DIP: f32 = 8.0;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(super) enum ToolbarAction {
    Back,
    Reload,
    AlwaysOnTop,
    Select,
    Cancel,
}

#[derive(Copy, Clone, Debug)]
pub(super) struct ToolbarLayout {
    pub buttons: [(ToolbarAction, RectF); 5],
    pub address_bar: RectF,
}

pub(super) fn layout(width_dip: f32) -> ToolbarLayout {
    let gap = 8.0;
    let pad = 12.0;
    let y = 8.0;
    let h = 30.0;
    let compact = width_dip < 680.0;
    let w_back = if compact { 54.0 } else { 70.0 };
    let w_reload = if compact { 54.0 } else { 70.0 };
    let w_pin = if compact { 60.0 } else { 72.0 };
    let w_select = if compact { 90.0 } else { 112.0 };
    let w_cancel = if compact { 56.0 } else { 72.0 };

    let x_back = pad;
    let x_reload = x_back + w_back + gap;
    let x_cancel = (width_dip - pad - w_cancel).max(x_reload + w_reload + gap);
    let x_select = (x_cancel - gap - w_select).max(x_reload + w_reload + gap);
    let x_pin = (x_select - gap - w_pin).max(x_reload + w_reload + gap);

    let addr_x = x_reload + w_reload + gap;
    let addr_w = (x_pin - gap - addr_x).max(0.0);

    ToolbarLayout {
        buttons: [
            (ToolbarAction::Back, RectF::new(x_back, y, w_back, h)),
            (ToolbarAction::Reload, RectF::new(x_reload, y, w_reload, h)),
            (ToolbarAction::AlwaysOnTop, RectF::new(x_pin, y, w_pin, h)),
            (ToolbarAction::Select, RectF::new(x_select, y, w_select, h)),
            (ToolbarAction::Cancel, RectF::new(x_cancel, y, w_cancel, h)),
        ],
        address_bar: RectF::new(addr_x, y, addr_w, h),
    }
}

/// Computes the physical screen rectangle for the native address-bar popup inside `work`.
pub(super) fn address_bar_screen_rect(work: ScreenRect, scale: f32) -> Option<ScreenRect> {
    let scale = scale.max(0.5);
    let width_dip = work.w as f32 / scale;
    let rect = layout(width_dip).address_bar;
    if rect.w < 64.0 {
        return None;
    }
    let inset_x = 8.0;
    let inset_y = 4.0;
    let x = work.x + ((rect.x + inset_x) * scale).round() as i32;
    let y = work.y + ((rect.y + inset_y) * scale).round() as i32;
    let w = ((rect.w - inset_x * 2.0) * scale).round().max(32.0) as u32;
    let h = ((rect.h - inset_y * 2.0) * scale).round().max(18.0) as u32;
    Some(ScreenRect::new(x, y, w, h))
}

pub(super) fn toolbar_hit(
    point: PhysPoint,
    width_px: u32,
    scale: f32,
    show_navigation_bar: bool,
) -> Option<ToolbarAction> {
    let scale = scale.max(0.5);
    let (x, y) = (point.x as f32 / scale, point.y as f32 / scale);
    let width_dip = width_px as f32 / scale;
    layout(width_dip)
        .buttons
        .into_iter()
        .filter(|(action, _)| {
            show_navigation_bar
                || matches!(
                    action,
                    ToolbarAction::AlwaysOnTop | ToolbarAction::Select | ToolbarAction::Cancel
                )
        })
        .find(|(_, r)| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
        .map(|(action, _)| action)
}

pub(super) fn draw(
    chrome: &mut WindowSurface,
    geometry: PickerGeometry,
    phase: PickerPhase,
    pointer: PhysPoint,
    accent: [u8; 3],
    show_navigation_bar: bool,
    always_on_top: bool,
) -> Result<()> {
    let client = chrome.size();
    let mut draw = chrome.begin_draw()?;
    let mut p = draw.painter();
    let scale = geometry.monitor_scale.max(0.5);
    let toolbar_h = geometry.toolbar_h as f32 / scale;
    let width = client.w as f32 / scale;
    let height = client.h as f32 / scale;
    let accent = Color::from_rgb8(accent[0], accent[1], accent[2]);
    let tb = layout(width);
    p.clear(Color::TRANSPARENT);
    // Unified dark toolbar background matching either the start canvas (#18191C) or active chrome (#1E1F22).
    let bar_bg = if show_navigation_bar {
        solid(30, 31, 34)
    } else {
        solid(24, 25, 28)
    };
    p.fill_rect(RectF::new(0.0, 0.0, width, toolbar_h), &bar_bg);
    if show_navigation_bar {
        p.fill_rect(
            RectF::new(0.0, (toolbar_h - 1.0).max(0.0), width, 1.0),
            &solid(47, 49, 54),
        );
    }

    if show_navigation_bar && tb.address_bar.w >= 64.0 {
        // Dark rounded address bar (#2B2D31) with crisp subtle border.
        p.fill_rounded_rect(tb.address_bar, 6.0, &solid(43, 45, 49));
        p.stroke_rounded_rect(tb.address_bar.inset(0.5), 6.0, 1.0, &solid(63, 65, 71));
    }

    let hover = toolbar_hit(pointer, client.w, scale, show_navigation_bar);
    let s = crate::system::locale::strings();
    for (action, rect) in tb.buttons {
        if !show_navigation_bar
            && !matches!(
                action,
                ToolbarAction::AlwaysOnTop | ToolbarAction::Select | ToolbarAction::Cancel
            )
        {
            continue;
        }
        let label = match action {
            ToolbarAction::Back => s.web_back,
            ToolbarAction::Reload => s.reload,
            ToolbarAction::AlwaysOnTop => s.picker_pin_top,
            ToolbarAction::Select => s.select_region,
            ToolbarAction::Cancel => s.cancel,
        };
        let enabled = action != ToolbarAction::Select
            || (phase == PickerPhase::Browse && show_navigation_bar);
        let pin_active = action == ToolbarAction::AlwaysOnTop && always_on_top;
        let fill = if action == ToolbarAction::Select
            && matches!(phase, PickerPhase::Select { .. } | PickerPhase::Committing)
        {
            Brush::Solid(Color { a: 0.42, ..accent })
        } else if action == ToolbarAction::Select && enabled {
            if hover == Some(action) {
                Brush::Solid(accent)
            } else {
                Brush::Solid(Color { a: 0.88, ..accent })
            }
        } else if pin_active {
            Brush::Solid(Color {
                a: if hover == Some(action) { 0.36 } else { 0.24 },
                ..accent
            })
        } else if enabled && hover == Some(action) {
            solid(56, 58, 64)
        } else {
            solid(43, 45, 49)
        };
        p.fill_rounded_rect(rect, 6.0, &fill);
        if pin_active {
            p.stroke_rounded_rect(rect.inset(0.5), 6.0, 1.0, &Brush::Solid(accent));
        } else if action != ToolbarAction::Select || !enabled {
            p.stroke_rounded_rect(rect.inset(0.5), 6.0, 1.0, &solid(60, 62, 68));
        }
        let label_color = if !enabled {
            Color::from_rgb8(148, 155, 164)
        } else if action == ToolbarAction::AlwaysOnTop && !always_on_top && hover != Some(action) {
            Color::from_rgb8(181, 186, 193)
        } else {
            Color::from_rgb8(242, 243, 245)
        };
        text(
            &mut p,
            label,
            RectF {
                y: rect.y + 6.0,
                ..rect
            },
            label_color,
        );
    }

    match phase {
        PickerPhase::Loading => {
            p.fill_rect(
                RectF::new(0.0, toolbar_h, width, height - toolbar_h),
                &solid(24, 25, 28),
            );
            text(
                &mut p,
                s.picker_loading,
                RectF::new(0.0, toolbar_h + 28.0, width, 24.0),
                Color::from_rgb8(242, 243, 245),
            );
        }
        PickerPhase::Select { anchor, current } => {
            let selection = anchor.map(|start| ScreenRect::from_corners(start, current));
            let scrim = Brush::Solid(Color {
                a: 0.48,
                ..Color::from_rgb8(8, 13, 23)
            });
            if let Some(selection) = selection.filter(|rect| !rect.is_empty()) {
                let x = selection.x as f32 / scale;
                let y = selection.y as f32 / scale;
                let w = selection.w as f32 / scale;
                let h = selection.h as f32 / scale;
                for rect in [
                    RectF::new(0.0, toolbar_h, width, (y - toolbar_h).max(0.0)),
                    RectF::new(0.0, y + h, width, (height - y - h).max(0.0)),
                    RectF::new(0.0, y, x, h),
                    RectF::new(x + w, y, (width - x - w).max(0.0), h),
                ] {
                    if rect.w > 0.0 && rect.h > 0.0 {
                        p.fill_rect(rect, &scrim);
                    }
                }
                p.stroke_rounded_rect(RectF::new(x, y, w, h), 0.0, 1.5, &Brush::Solid(accent));
                let region = geometry.selection_to_css(selection);
                let (vw, vh) = geometry.viewport_css();
                let label = format!(
                    "{:.0} × {:.0} CSS px · {} {vw}×{vh}",
                    region.w, region.h, s.viewport
                );
                hud(&mut p, &label, x, y + h + 10.0, width, height);
            } else {
                p.fill_rect(
                    RectF::new(0.0, toolbar_h, width, height - toolbar_h),
                    &scrim,
                );
                hud(
                    &mut p,
                    s.picker_drag,
                    current.x as f32 / scale + 14.0,
                    (current.y as f32 / scale + 14.0).max(toolbar_h + 8.0),
                    width,
                    height,
                );
            }
        }
        PickerPhase::Browse | PickerPhase::Committing | PickerPhase::Done => {}
    }

    // Crisp 1px dark outer border framing the rounded floating workbench.
    let line = 1.0 / scale;
    let half = line * 0.5;
    p.stroke_rounded_rect(
        RectF::new(
            half,
            half,
            (width - line).max(0.0),
            (height - line).max(0.0),
        ),
        (WORKBENCH_CORNER_DIP - half).max(0.0),
        line,
        &solid(56, 58, 64),
    );

    p.finish()?;
    draw.end_draw()?;
    chrome.present()
}

fn solid(r: u8, g: u8, b: u8) -> Brush {
    Brush::Solid(Color::from_rgb8(r, g, b))
}

fn hud(p: &mut dyn Painter, label: &str, x: f32, y: f32, width: f32, height: f32) {
    let w = 328.0_f32.min(width);
    let rect = RectF::new(
        x.clamp(0.0, (width - w).max(0.0)),
        y.clamp(0.0, (height - 26.0).max(0.0)),
        w,
        25.0,
    );
    p.fill_rounded_rect(rect, 5.0, &solid(30, 31, 34));
    text(
        p,
        label,
        RectF {
            y: rect.y + 4.0,
            ..rect
        },
        Color::from_rgb8(242, 243, 245),
    );
}

fn text(p: &mut dyn Painter, label: &str, bounds: RectF, color: Color) {
    p.draw_text(
        label,
        bounds,
        &TextStyle {
            size_dip: 13.0,
            weight: 600,
            color,
            align: TextAlign::Center,
            wrap: false,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_keeps_12dp_side_padding_and_non_overlapping_buttons() {
        for width in [640.0, 960.0, 1574.0] {
            let tb = layout(width);
            let [(_, back), (_, reload), (_, pin), (_, select), (_, cancel)] = tb.buttons;
            assert_eq!(back.x, 12.0);
            assert!((cancel.x + cancel.w - (width - 12.0)).abs() < 0.01);
            assert!(back.x + back.w < reload.x);
            assert!(reload.x + reload.w < tb.address_bar.x);
            assert!(tb.address_bar.w >= 200.0);
            assert!(tb.address_bar.x + tb.address_bar.w < pin.x);
            assert!(pin.x + pin.w < select.x);
            assert!(select.x + select.w < cancel.x);

            let pin_center = PhysPoint {
                x: (pin.x + pin.w * 0.5).round() as i32,
                y: (pin.y + pin.h * 0.5).round() as i32,
            };
            assert_eq!(
                toolbar_hit(pin_center, width as u32, 1.0, true),
                Some(ToolbarAction::AlwaysOnTop)
            );
            assert_eq!(
                toolbar_hit(pin_center, width as u32, 1.0, false),
                Some(ToolbarAction::AlwaysOnTop)
            );
        }
    }
}
