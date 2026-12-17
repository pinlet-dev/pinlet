use crate::geometry::{saturating_position, PhysPoint, PhysSize, ScreenRect};

pub const HUD_GAP_DIP: u32 = 14;
pub const SELECTION_HINT: &str = "Release: pin  ·  Ctrl: copy  ·  Shift: save  ·  Esc: cancel";

pub fn format_selection(rect: &ScreenRect) -> String {
    format!("{} × {}  ·  ({}, {})", rect.w, rect.h, rect.x, rect.y)
}

pub fn hint_line(has_started_drag: bool) -> Option<&'static str> {
    (!has_started_drag).then_some(SELECTION_HINT)
}

/// Positions the HUD in physical pixels. Supply the 14-DIP gap scaled for the monitor.
/// Each axis flips independently, then the rectangle is clipped to the available monitor size.
pub fn place_hud(
    cursor: PhysPoint,
    hud_size: PhysSize,
    monitor: &ScreenRect,
    gap_px: u32,
) -> ScreenRect {
    let w = hud_size.w.min(monitor.w);
    let h = hud_size.h.min(monitor.h);
    ScreenRect::new(
        place_axis(cursor.x, monitor.x, monitor.right(), w, gap_px),
        place_axis(cursor.y, monitor.y, monitor.bottom(), h, gap_px),
        w,
        h,
    )
}

fn place_axis(cursor: i32, start: i32, end: i64, extent: u32, gap: u32) -> i32 {
    let start = i64::from(start);
    let cursor = i64::from(cursor).clamp(start, end);
    let extent = i64::from(extent);
    let gap = i64::from(gap);
    let trailing = cursor + gap;
    let origin = if trailing + extent <= end {
        trailing
    } else {
        cursor - gap - extent
    };
    saturating_position(origin.clamp(start, end - extent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_physical_pixels_and_hides_hints_after_first_drag() {
        let rect = ScreenRect::new(-1280, 200, 640, 360);
        assert_eq!(format_selection(&rect), "640 × 360  ·  (-1280, 200)");
        assert_eq!(
            hint_line(false),
            Some("Release: pin  ·  Ctrl: copy  ·  Shift: save  ·  Esc: cancel")
        );
        assert_eq!(hint_line(true), None);
    }

    #[test]
    fn prefers_below_right_then_flips_at_each_edge() {
        let monitor = ScreenRect::new(-2560, -200, 2560, 1440);
        let hud = PhysSize::new(160, 60);
        let gap = 21;
        assert_eq!(
            place_hud(PhysPoint { x: -900, y: 40 }, hud, &monitor, gap),
            ScreenRect::new(-879, 61, 160, 60)
        );
        assert_eq!(
            place_hud(PhysPoint { x: -10, y: 40 }, hud, &monitor, gap),
            ScreenRect::new(-191, 61, 160, 60)
        );
        assert_eq!(
            place_hud(PhysPoint { x: -900, y: 1220 }, hud, &monitor, gap),
            ScreenRect::new(-879, 1139, 160, 60)
        );
        assert_eq!(
            place_hud(PhysPoint { x: -10, y: 1220 }, hud, &monitor, gap),
            ScreenRect::new(-191, 1139, 160, 60)
        );
    }

    #[test]
    fn stays_contained_with_oversized_hud_and_cursor_outside_bounds() {
        let monitor = ScreenRect::new(-100, -100, 20, 20);
        let rect = place_hud(
            PhysPoint {
                x: i32::MAX,
                y: i32::MIN,
            },
            PhysSize::new(u32::MAX, u32::MAX),
            &monitor,
            u32::MAX,
        );
        assert_eq!(rect, monitor);
        let tiny_hud = place_hud(
            PhysPoint {
                x: i32::MAX,
                y: i32::MIN,
            },
            PhysSize::new(2, 3),
            &ScreenRect::new(i32::MIN, i32::MIN, u32::MAX, u32::MAX),
            u32::MAX,
        );
        assert!(ScreenRect::new(i32::MIN, i32::MIN, u32::MAX, u32::MAX).contains_rect(&tiny_hud));
    }
}
