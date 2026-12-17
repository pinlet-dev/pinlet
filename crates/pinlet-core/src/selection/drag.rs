use crate::geometry::{saturating_position, MonitorId, MonitorInfo, PhysPoint, ScreenRect};

pub const DEFAULT_MIN_SELECTION_PX: u32 = 8;

/// An active drag locked to the full bounds of the monitor where it began.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DragTracker {
    anchor: PhysPoint,
    current: PhysPoint,
    monitor: MonitorId,
    bounds: ScreenRect,
}

impl DragTracker {
    pub fn begin(point: PhysPoint, monitor: &MonitorInfo) -> Self {
        let anchor = clamp_endpoint(point, &monitor.bounds);
        Self {
            anchor,
            current: anchor,
            monitor: monitor.id,
            bounds: monitor.bounds,
        }
    }

    pub fn update(&mut self, point: PhysPoint) -> ScreenRect {
        self.current = clamp_endpoint(point, &self.bounds);
        self.rect()
    }

    pub fn rect(&self) -> ScreenRect {
        ScreenRect::from_corners(self.anchor, self.current)
    }

    pub fn monitor_id(&self) -> MonitorId {
        self.monitor
    }

    /// Uses the release point even if no mouse-move event reported it.
    /// Tiny selections return `None` so the caller can wait for another drag.
    pub fn finish(mut self, point: PhysPoint, min_selection_px: u32) -> Option<ScreenRect> {
        let rect = self.update(point);
        let minimum = min_selection_px.max(1);
        (rect.w >= minimum && rect.h >= minimum).then_some(rect)
    }
}

fn clamp_endpoint(point: PhysPoint, bounds: &ScreenRect) -> PhysPoint {
    // An endpoint may touch the exclusive edge so the selection can include the final pixel.
    PhysPoint {
        x: saturating_position(i64::from(point.x).clamp(i64::from(bounds.x), bounds.right())),
        y: saturating_position(i64::from(point.y).clamp(i64::from(bounds.y), bounds.bottom())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left_monitor() -> MonitorInfo {
        MonitorInfo {
            id: MonitorId(2),
            name: "Left".to_owned(),
            bounds: ScreenRect::new(-2560, -200, 2560, 1440),
            work_area: ScreenRect::new(-2560, -200, 2560, 1400),
            dpi: 144,
            scale: 1.5,
            is_primary: false,
            refresh_hz: 60.0,
        }
    }

    #[test]
    fn drag_normalizes_both_axes_in_virtual_desktop_pixels() {
        let monitor = left_monitor();
        let top_left = PhysPoint { x: -1320, y: 20 };
        let bottom_right = PhysPoint { x: -680, y: 380 };
        let expected = ScreenRect::new(-1320, 20, 640, 360);
        for (anchor, release) in [(top_left, bottom_right), (bottom_right, top_left)] {
            let mut drag = DragTracker::begin(anchor, &monitor);
            assert!(drag.rect().is_empty());
            assert_eq!(drag.monitor_id(), MonitorId(2));
            assert_eq!(drag.update(release), expected);
            assert_eq!(
                drag.finish(release, DEFAULT_MIN_SELECTION_PX),
                Some(expected)
            );
        }
    }

    #[test]
    fn clamps_the_endpoint_to_the_anchor_monitor() {
        let monitor = left_monitor();
        let mut drag = DragTracker::begin(PhysPoint { x: -20, y: 40 }, &monitor);
        assert_eq!(
            drag.update(PhysPoint { x: 650, y: 4000 }),
            ScreenRect::new(-20, 40, 20, 1200)
        );
        let reversed = drag.update(PhysPoint {
            x: i32::MIN,
            y: i32::MIN,
        });
        assert_eq!(reversed, ScreenRect::new(-2560, -200, 2540, 240));
        assert!(monitor.bounds.contains_rect(&reversed));
    }

    #[test]
    fn enforces_the_minimum_after_clipping_and_uses_the_release_position() {
        let monitor = left_monitor();
        let drag = DragTracker::begin(PhysPoint { x: -8, y: 10 }, &monitor);
        assert_eq!(
            drag.finish(PhysPoint { x: 20, y: 18 }, DEFAULT_MIN_SELECTION_PX),
            Some(ScreenRect::new(-8, 10, 8, 8))
        );
        assert_eq!(
            drag.finish(PhysPoint { x: 20, y: 17 }, DEFAULT_MIN_SELECTION_PX),
            None
        );
        let nearer_edge = DragTracker::begin(PhysPoint { x: -7, y: 10 }, &monitor);
        assert_eq!(
            nearer_edge.finish(PhysPoint { x: 20, y: 70 }, DEFAULT_MIN_SELECTION_PX),
            None
        );
        assert_eq!(drag.finish(PhysPoint { x: -8, y: 10 }, 0), None);
    }
}
