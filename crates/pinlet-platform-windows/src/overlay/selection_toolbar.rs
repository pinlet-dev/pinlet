//! Top-center mode switcher toolbar on the selection overlay
//! (Capture / OCR Region / Record Region / Full Screen).

use pinlet_core::{
    geometry::{MonitorInfo, PhysPoint, PhysSize, ScreenRect},
    ocr::CaptureMode,
    scroll_capture::{place_action_bar, CHROME_GAP_DIP},
};
use pinlet_ui::{Brush, Color, Painter, PointF, RectF, TextAlign, TextStyle};

const BAR_HEIGHT_DIP: f32 = 36.0;
const BAR_TOP_GAP_DIP: f32 = 16.0;
const BTN_HEIGHT_DIP: f32 = 28.0;
const BTN_PAD_X_DIP: f32 = 10.0;
const BTN_GAP_DIP: f32 = 6.0;
const BAR_PAD_X_DIP: f32 = 8.0;
const BTN_WIDTH_DIP: f32 = 100.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum ToolbarAction {
    Capture,
    OcrRegion,
    RecordRegion,
    RecordFullScreen,
}

impl ToolbarAction {
    #[allow(dead_code)]
    pub const fn capture_mode(self) -> CaptureMode {
        match self {
            Self::Capture => CaptureMode::Screenshot,
            Self::OcrRegion => CaptureMode::OcrRegion,
            Self::RecordRegion => CaptureMode::RecordRegion,
            Self::RecordFullScreen => CaptureMode::RecordFullScreen,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum OverlayMode {
    Capture,
    OcrRegion,
    Realtime,
    RecordRegion,
}

impl OverlayMode {
    pub const fn shows_toolbar(self) -> bool {
        matches!(self, Self::Capture | Self::OcrRegion | Self::RecordRegion)
    }

    pub const fn is_transparent(self) -> bool {
        matches!(self, Self::Realtime | Self::RecordRegion)
    }

    pub const fn accent(self, user_accent: Color) -> Color {
        match self {
            Self::Capture => user_accent,
            Self::OcrRegion => Color::from_rgb8(0x10, 0xB9, 0x81),
            Self::Realtime => Color {
                r: 0.0,
                g: 0.90,
                b: 1.0,
                a: 1.0,
            },
            Self::RecordRegion => Color {
                r: 0.94,
                g: 0.27,
                b: 0.27,
                a: 1.0,
            },
        }
    }
}

pub(super) struct ToolbarLayout {
    pub container: RectF,
    pub buttons: [(ToolbarAction, RectF); 4],
}

pub(super) fn toolbar_layout(monitor: &MonitorInfo, scale: f32) -> ToolbarLayout {
    let mon_w = monitor.bounds.w as f32 / scale;
    let total_w = BAR_PAD_X_DIP * 2.0 + BTN_WIDTH_DIP * 4.0 + BTN_GAP_DIP * 3.0;
    let x = ((mon_w - total_w) * 0.5).max(8.0);
    let y = BAR_TOP_GAP_DIP;
    let container = RectF::new(x, y, total_w, BAR_HEIGHT_DIP);
    let btn_y = y + (BAR_HEIGHT_DIP - BTN_HEIGHT_DIP) * 0.5;
    let bx0 = x + BAR_PAD_X_DIP;
    let bx1 = bx0 + BTN_WIDTH_DIP + BTN_GAP_DIP;
    let bx2 = bx1 + BTN_WIDTH_DIP + BTN_GAP_DIP;
    let bx3 = bx2 + BTN_WIDTH_DIP + BTN_GAP_DIP;
    ToolbarLayout {
        container,
        buttons: [
            (
                ToolbarAction::Capture,
                RectF::new(bx0, btn_y, BTN_WIDTH_DIP, BTN_HEIGHT_DIP),
            ),
            (
                ToolbarAction::OcrRegion,
                RectF::new(bx1, btn_y, BTN_WIDTH_DIP, BTN_HEIGHT_DIP),
            ),
            (
                ToolbarAction::RecordRegion,
                RectF::new(bx2, btn_y, BTN_WIDTH_DIP, BTN_HEIGHT_DIP),
            ),
            (
                ToolbarAction::RecordFullScreen,
                RectF::new(bx3, btn_y, BTN_WIDTH_DIP, BTN_HEIGHT_DIP),
            ),
        ],
    }
}

pub(super) fn hit_test_toolbar(
    monitor: &MonitorInfo,
    point: PhysPoint,
    mode: OverlayMode,
) -> Option<ToolbarAction> {
    if !mode.shows_toolbar() {
        return None;
    }
    let scale = monitor.scale.max(0.5);
    let local = PointF::new(
        (point.x - monitor.bounds.x) as f32 / scale,
        (point.y - monitor.bounds.y) as f32 / scale,
    );
    let layout = toolbar_layout(monitor, scale);
    layout
        .buttons
        .into_iter()
        .find_map(|(action, rect)| rect.contains(local).then_some(action))
}

pub(super) fn draw_toolbar(
    painter: &mut dyn Painter,
    monitor: &MonitorInfo,
    mode: OverlayMode,
    accent: Color,
    pointer: Option<PhysPoint>,
) {
    if !mode.shows_toolbar() {
        return;
    }
    let scale = painter.dpi_scale();
    let layout = toolbar_layout(monitor, scale);
    let local_ptr = pointer.map(|pt| {
        PointF::new(
            (pt.x - monitor.bounds.x) as f32 / scale,
            (pt.y - monitor.bounds.y) as f32 / scale,
        )
    });
    painter.fill_rounded_rect(
        layout.container,
        10.0,
        &Brush::Solid(Color {
            r: 0.08,
            g: 0.09,
            b: 0.12,
            a: 0.88,
        }),
    );
    painter.stroke_rounded_rect(
        layout.container.inset(0.5),
        10.0,
        1.0,
        &Brush::Solid(Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.16,
        }),
    );

    let s = crate::system::locale::strings();
    let labels = [
        (ToolbarAction::Capture, s.toolbar_capture),
        (ToolbarAction::OcrRegion, s.toolbar_ocr_region),
        (ToolbarAction::RecordRegion, s.toolbar_record_region),
        (ToolbarAction::RecordFullScreen, s.toolbar_record_fullscreen),
    ];

    for ((action, rect), (_, label)) in layout.buttons.into_iter().zip(labels) {
        let active = (action == ToolbarAction::Capture && mode == OverlayMode::Capture)
            || (action == ToolbarAction::OcrRegion && mode == OverlayMode::OcrRegion)
            || (action == ToolbarAction::RecordRegion && mode == OverlayMode::RecordRegion);
        let hovered = local_ptr.is_some_and(|pt| rect.contains(pt));
        let fill = if active {
            Color { a: 0.92, ..accent }
        } else if hovered {
            Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.14,
            }
        } else {
            Color::TRANSPARENT
        };
        if fill.a > 0.0 {
            painter.fill_rounded_rect(rect, 7.0, &Brush::Solid(fill));
        }
        let style = TextStyle {
            size_dip: 12.0,
            weight: if active { 600 } else { 500 },
            color: Color::from_rgb8(255, 255, 255),
            align: TextAlign::Center,
            wrap: false,
        };
        let text_rect = RectF::new(
            rect.x + BTN_PAD_X_DIP * 0.25,
            rect.y + (rect.h - 16.0) * 0.5,
            (rect.w - BTN_PAD_X_DIP * 0.5).max(0.0),
            18.0,
        );
        painter.draw_text(label, text_rect, &style);
    }
}

const LOCKED_BAR_H_DIP: f32 = 38.0;
const LOCKED_BTN_H_DIP: f32 = 28.0;
const LOCKED_PAD_X_DIP: f32 = 8.0;
const LOCKED_GAP_DIP: f32 = 6.0;
const SCROLL_BTN_W_DIP: f32 = 124.0;
const CONFIRM_BTN_W_DIP: f32 = 76.0;
const CANCEL_BTN_W_DIP: f32 = 32.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum LockedAction {
    ScrollCapture,
    Confirm,
    Cancel,
}

pub(super) struct LockedToolbarLayout {
    pub container: RectF,
    pub buttons: [(LockedAction, RectF); 3],
}

pub(super) fn locked_toolbar_layout(
    monitor: &MonitorInfo,
    locked_rect: ScreenRect,
    scale: f32,
) -> LockedToolbarLayout {
    let scale = scale.max(0.5);
    let total_w = LOCKED_PAD_X_DIP * 2.0
        + SCROLL_BTN_W_DIP
        + CONFIRM_BTN_W_DIP
        + CANCEL_BTN_W_DIP
        + LOCKED_GAP_DIP * 2.0;
    let phys_size = PhysSize::new(
        (total_w * scale).ceil().max(16.0) as u32,
        (LOCKED_BAR_H_DIP * scale).ceil().max(16.0) as u32,
    );
    let gap_px = (CHROME_GAP_DIP * scale).round() as i32;
    let bar_phys = place_action_bar(locked_rect, phys_size, monitor.bounds, gap_px);
    let local = bar_phys.to_local(monitor.bounds.origin());
    let container = RectF::new(
        local.x as f32 / scale,
        local.y as f32 / scale,
        total_w,
        LOCKED_BAR_H_DIP,
    );
    let btn_y = container.y + (LOCKED_BAR_H_DIP - LOCKED_BTN_H_DIP) * 0.5;
    let x0 = container.x + LOCKED_PAD_X_DIP;
    let x1 = x0 + SCROLL_BTN_W_DIP + LOCKED_GAP_DIP;
    let x2 = x1 + CONFIRM_BTN_W_DIP + LOCKED_GAP_DIP;
    LockedToolbarLayout {
        container,
        buttons: [
            (
                LockedAction::ScrollCapture,
                RectF::new(x0, btn_y, SCROLL_BTN_W_DIP, LOCKED_BTN_H_DIP),
            ),
            (
                LockedAction::Confirm,
                RectF::new(x1, btn_y, CONFIRM_BTN_W_DIP, LOCKED_BTN_H_DIP),
            ),
            (
                LockedAction::Cancel,
                RectF::new(x2, btn_y, CANCEL_BTN_W_DIP, LOCKED_BTN_H_DIP),
            ),
        ],
    }
}

pub(super) fn hit_test_locked_toolbar(
    monitor: &MonitorInfo,
    locked_rect: ScreenRect,
    point: PhysPoint,
) -> Option<LockedAction> {
    let scale = monitor.scale.max(0.5);
    let local = PointF::new(
        (point.x - monitor.bounds.x) as f32 / scale,
        (point.y - monitor.bounds.y) as f32 / scale,
    );
    let layout = locked_toolbar_layout(monitor, locked_rect, scale);
    layout
        .buttons
        .into_iter()
        .find_map(|(action, rect)| rect.contains(local).then_some(action))
}

pub(super) fn point_in_locked_toolbar(
    monitor: &MonitorInfo,
    locked_rect: ScreenRect,
    point: PhysPoint,
) -> bool {
    let scale = monitor.scale.max(0.5);
    let local = PointF::new(
        (point.x - monitor.bounds.x) as f32 / scale,
        (point.y - monitor.bounds.y) as f32 / scale,
    );
    locked_toolbar_layout(monitor, locked_rect, scale)
        .container
        .contains(local)
}

pub(super) fn draw_locked_toolbar(
    painter: &mut dyn Painter,
    monitor: &MonitorInfo,
    locked_rect: ScreenRect,
    accent: Color,
    pointer: Option<PhysPoint>,
) {
    let scale = painter.dpi_scale();
    let layout = locked_toolbar_layout(monitor, locked_rect, scale);
    let local_ptr = pointer.map(|pt| {
        PointF::new(
            (pt.x - monitor.bounds.x) as f32 / scale,
            (pt.y - monitor.bounds.y) as f32 / scale,
        )
    });

    painter.fill_rounded_rect(
        layout.container,
        10.0,
        &Brush::Solid(Color {
            r: 0.08,
            g: 0.09,
            b: 0.12,
            a: 0.92,
        }),
    );
    painter.stroke_rounded_rect(
        layout.container.inset(0.5),
        10.0,
        1.0,
        &Brush::Solid(Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.18,
        }),
    );

    let s = crate::system::locale::strings();
    for (action, rect) in layout.buttons {
        let hovered = local_ptr.is_some_and(|pt| rect.contains(pt));
        let (fill, label, weight) = match action {
            LockedAction::ScrollCapture => (
                if hovered {
                    Color {
                        r: 0.14,
                        g: 0.62,
                        b: 0.88,
                        a: 0.95,
                    }
                } else {
                    Color {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.11,
                    }
                },
                s.scroll_capture,
                600,
            ),
            LockedAction::Confirm => (
                if hovered {
                    Color { a: 1.0, ..accent }
                } else {
                    Color { a: 0.88, ..accent }
                },
                s.scroll_confirm,
                600,
            ),
            LockedAction::Cancel => (
                if hovered {
                    Color {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.18,
                    }
                } else {
                    Color::TRANSPARENT
                },
                "✕",
                500,
            ),
        };
        if fill.a > 0.0 {
            painter.fill_rounded_rect(rect, 7.0, &Brush::Solid(fill));
        }
        let style = TextStyle {
            size_dip: 12.0,
            weight,
            color: Color::from_rgb8(255, 255, 255),
            align: TextAlign::Center,
            wrap: false,
        };
        let text_rect = RectF::new(
            rect.x + 4.0,
            rect.y + (rect.h - 16.0) * 0.5,
            (rect.w - 8.0).max(0.0),
            18.0,
        );
        painter.draw_text(label, text_rect, &style);
    }
}
