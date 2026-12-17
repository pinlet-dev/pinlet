//! Pure-Rust vertical image stitching and layout math for manual wheel-driven scrolling screenshots.

mod matcher;
mod stitcher;

#[cfg(test)]
mod tests;

pub use stitcher::{ScrollStitcher, StitchStatus, DEFAULT_MAX_HEIGHT_PX};

use crate::geometry::{PhysSize, ScreenRect};

/// Default gap (DIP) between the selection border and adjacent scroll-capture chrome.
pub const CHROME_GAP_DIP: f32 = 12.0;

/// User action chosen from the floating scroll-capture control bar.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ScrollCaptureAction {
    Copy,
    Save,
    Pin,
    Cancel,
}

/// Side on which the real-time long-image preview window is placed relative to the selection frame.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PreviewSide {
    Right,
    Left,
}

/// Places the compact side preview window to the right of `selection`, automatically flipping
/// to the left when the monitor has insufficient room on the right.
pub fn place_preview_window(
    selection: ScreenRect,
    preview_size: PhysSize,
    monitor_work_area: ScreenRect,
    gap_px: i32,
) -> (ScreenRect, PreviewSide) {
    let gap = i64::from(gap_px.max(0));
    let w = i64::from(preview_size.w);
    let h = i64::from(preview_size.h);

    let right_x = selection.right().saturating_add(gap);
    let left_x = i64::from(selection.x).saturating_sub(gap).saturating_sub(w);

    let fits_right = right_x.saturating_add(w) <= monitor_work_area.right();
    let fits_left = left_x >= i64::from(monitor_work_area.x);

    let (x, side) = if fits_right {
        (right_x, PreviewSide::Right)
    } else if fits_left {
        (left_x, PreviewSide::Left)
    } else {
        // Choose whichever side has more remaining space, then clamp inside work area.
        let space_right = monitor_work_area.right().saturating_sub(selection.right());
        let space_left = i64::from(selection.x).saturating_sub(i64::from(monitor_work_area.x));
        if space_right >= space_left {
            (right_x, PreviewSide::Right)
        } else {
            (left_x, PreviewSide::Left)
        }
    };

    let y = i64::from(selection.y)
        .max(i64::from(monitor_work_area.y))
        .min(
            monitor_work_area
                .bottom()
                .saturating_sub(h)
                .max(i64::from(monitor_work_area.y)),
        );
    let clamped = ScreenRect::new(x as i32, y as i32, preview_size.w, preview_size.h)
        .clamp_inside(&monitor_work_area);
    (clamped, side)
}

/// Places a floating action toolbar directly below `selection`, falling back above or
/// near the bottom inside `monitor_bounds` when space below is insufficient.
pub fn place_action_bar(
    selection: ScreenRect,
    bar_size: PhysSize,
    monitor_bounds: ScreenRect,
    gap_px: i32,
) -> ScreenRect {
    let gap = i64::from(gap_px.max(0));
    let w = i64::from(bar_size.w);
    let h = i64::from(bar_size.h);

    // Center horizontally under the selection box (or align right edge if narrow).
    let centered_x = i64::from(selection.x) + (i64::from(selection.w) - w) / 2;
    let below_y = selection.bottom().saturating_add(gap);
    let above_y = i64::from(selection.y).saturating_sub(gap).saturating_sub(h);

    let y = if below_y.saturating_add(h) <= monitor_bounds.bottom() {
        below_y
    } else if above_y >= i64::from(monitor_bounds.y) {
        above_y
    } else {
        monitor_bounds
            .bottom()
            .saturating_sub(h)
            .saturating_sub(gap)
            .max(i64::from(monitor_bounds.y))
    };

    ScreenRect::new(centered_x as i32, y as i32, bar_size.w, bar_size.h)
        .clamp_inside(&monitor_bounds)
}
