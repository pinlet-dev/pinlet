use std::cmp::Reverse;

use serde::{Deserialize, Serialize};

use super::{PhysPoint, ScreenRect};

/// Platform-defined identifier, stable only within a display configuration.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MonitorId(pub u64);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub id: MonitorId,
    pub name: String,
    pub bounds: ScreenRect,
    pub work_area: ScreenRect,
    pub dpi: u32,
    pub scale: f32,
    pub is_primary: bool,
    /// Zero indicates an unknown refresh rate.
    pub refresh_hz: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VirtualDesktop {
    pub monitors: Vec<MonitorInfo>,
}

impl VirtualDesktop {
    pub fn bounds(&self) -> ScreenRect {
        self.monitors
            .iter()
            .map(|monitor| monitor.bounds)
            .filter(|bounds| !bounds.is_empty())
            .reduce(|bounds, monitor| bounds.union(&monitor))
            .unwrap_or_default()
    }

    pub fn primary(&self) -> Option<&MonitorInfo> {
        self.monitors.iter().find(|monitor| monitor.is_primary)
    }

    pub fn monitor_at(&self, p: PhysPoint) -> Option<&MonitorInfo> {
        self.monitors
            .iter()
            .find(|monitor| monitor.bounds.contains_point(p))
    }

    /// Prefers the largest intersecting area, then uses center distance if there is no overlap.
    /// Equal candidates retain the order supplied by the platform.
    pub fn monitor_for_rect(&self, r: &ScreenRect) -> Option<&MonitorInfo> {
        self.monitors
            .iter()
            .filter(|monitor| !monitor.bounds.is_empty())
            .min_by_key(|monitor| {
                let overlap = r.intersect(&monitor.bounds).map_or(0, |rect| rect.area());
                let distance = if overlap == 0 {
                    center_distance_squared(r, &monitor.bounds)
                } else {
                    0
                };
                (Reverse(overlap), distance)
            })
    }

    pub fn get(&self, id: MonitorId) -> Option<&MonitorInfo> {
        self.monitors.iter().find(|monitor| monitor.id == id)
    }

    /// Keeps fully visible rectangles in place. Otherwise fits into the selected monitor.
    pub fn clamp_rect_visible(&self, r: &ScreenRect) -> ScreenRect {
        if self.covers(r) {
            return *r;
        }
        self.monitor_for_rect(r)
            .map_or(*r, |monitor| r.clamp_inside(&monitor.bounds))
    }

    fn covers(&self, rect: &ScreenRect) -> bool {
        if self
            .monitors
            .iter()
            .any(|monitor| monitor.bounds.contains_rect(rect))
        {
            return true;
        }
        if rect.is_empty() {
            return false;
        }

        let mut intersections: Vec<_> = self
            .monitors
            .iter()
            .filter_map(|monitor| monitor.bounds.intersect(rect))
            .collect();
        intersections.sort_unstable_by_key(|part| part.y);

        // Within each vertical strip, the set of covering monitor rectangles is constant.
        let mut columns = vec![i64::from(rect.x), rect.right()];
        for part in &intersections {
            columns.extend([i64::from(part.x), part.right()]);
        }
        columns.sort_unstable();
        columns.dedup();
        columns.windows(2).all(|strip| {
            let mut bottom = i64::from(rect.y);
            for part in &intersections {
                if i64::from(part.y) > bottom {
                    break;
                }
                if i64::from(part.x) <= strip[0] && part.right() >= strip[1] {
                    bottom = bottom.max(part.bottom());
                    if bottom == rect.bottom() {
                        return true;
                    }
                }
            }
            false
        })
    }
}

fn center_distance_squared(a: &ScreenRect, b: &ScreenRect) -> i128 {
    // Doubled centers retain half-pixel precision without narrowing to signed screen coordinates.
    let dx = 2 * (i128::from(a.x) - i128::from(b.x)) + i128::from(a.w) - i128::from(b.w);
    let dy = 2 * (i128::from(a.y) - i128::from(b.y)) + i128::from(a.h) - i128::from(b.h);
    dx * dx + dy * dy
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(id: u64, bounds: ScreenRect, dpi: u32) -> MonitorInfo {
        MonitorInfo {
            id: MonitorId(id),
            name: format!("DISPLAY{id}"),
            bounds,
            work_area: ScreenRect::new(bounds.x, bounds.y, bounds.w, bounds.h.saturating_sub(40)),
            dpi,
            scale: dpi as f32 / 96.0,
            is_primary: id == 1,
            refresh_hz: 60.0,
        }
    }

    #[test]
    fn mixed_dpi_monitors_left_and_above_use_physical_pixels() {
        let desktop = VirtualDesktop {
            monitors: vec![
                monitor(3, ScreenRect::new(0, -900, 1600, 900), 120),
                monitor(2, ScreenRect::new(-2560, 0, 2560, 1440), 144),
                monitor(1, ScreenRect::new(0, 0, 1920, 1080), 96),
            ],
        };
        assert_eq!(desktop.bounds(), ScreenRect::new(-2560, -900, 4480, 2340));
        assert_eq!(desktop.primary().map(|m| m.id), Some(MonitorId(1)));
        assert_eq!(
            desktop.monitor_at(PhysPoint { x: -1, y: 10 }).map(|m| m.id),
            Some(MonitorId(2))
        );
        assert_eq!(
            desktop.monitor_at(PhysPoint { x: 10, y: -1 }).map(|m| m.id),
            Some(MonitorId(3))
        );
        assert_eq!(
            desktop.monitor_at(PhysPoint { x: 0, y: 0 }).map(|m| m.id),
            Some(MonitorId(1))
        );
        assert!(desktop.monitor_at(PhysPoint { x: -1, y: -1 }).is_none());
        assert_eq!(desktop.get(MonitorId(2)).map(|m| m.dpi), Some(144));
    }

    #[test]
    fn selects_by_overlap_then_distance_and_keeps_covered_spans() {
        let desktop = VirtualDesktop {
            monitors: vec![
                monitor(2, ScreenRect::new(-2560, 0, 2560, 1440), 144),
                monitor(1, ScreenRect::new(0, 0, 1920, 1080), 96),
            ],
        };
        let span = ScreenRect::new(-20, 100, 100, 80);
        assert_eq!(
            desktop.monitor_for_rect(&span).map(|m| m.id),
            Some(MonitorId(1))
        );
        assert_eq!(desktop.clamp_rect_visible(&span), span);
        let offscreen = ScreenRect::new(2100, -100, 200, 80);
        assert_eq!(
            desktop.monitor_for_rect(&offscreen).map(|m| m.id),
            Some(MonitorId(1))
        );
        assert_eq!(
            desktop.clamp_rect_visible(&offscreen),
            ScreenRect::new(1720, 0, 200, 80)
        );
        let tied = ScreenRect::new(-20, 100, 40, 80);
        assert_eq!(
            desktop.monitor_for_rect(&tied).map(|m| m.id),
            Some(MonitorId(2))
        );
    }

    #[test]
    fn gap_is_not_covered_by_the_desktop_bounds_or_duplicate_monitors() {
        let left = ScreenRect::new(-100, 0, 100, 100);
        let desktop = VirtualDesktop {
            monitors: vec![
                monitor(2, left, 96),
                monitor(3, left, 96),
                monitor(1, ScreenRect::new(20, 0, 100, 100), 96),
            ],
        };
        let rect = ScreenRect::new(-20, 20, 50, 20);
        assert!(desktop.bounds().contains_rect(&rect));
        assert_eq!(
            desktop.clamp_rect_visible(&rect),
            ScreenRect::new(-50, 20, 50, 20)
        );
    }

    #[test]
    fn staggered_monitors_can_cover_different_rows_of_a_strip() {
        let desktop = VirtualDesktop {
            monitors: vec![
                monitor(2, ScreenRect::new(-100, -50, 120, 50), 96),
                monitor(3, ScreenRect::new(-40, 0, 100, 50), 96),
                monitor(1, ScreenRect::new(0, -50, 100, 100), 96),
            ],
        };
        let covered = ScreenRect::new(-40, -10, 110, 20);
        assert_eq!(desktop.clamp_rect_visible(&covered), covered);
        let missing_lower_left = ScreenRect::new(-50, -10, 120, 20);
        assert_ne!(
            desktop.clamp_rect_visible(&missing_lower_left),
            missing_lower_left
        );
    }

    #[test]
    fn empty_desktop_has_no_target_and_leaves_placement_unchanged() {
        let desktop = VirtualDesktop::default();
        let rect = ScreenRect::new(-10, -10, 20, 20);
        assert_eq!(desktop.bounds(), ScreenRect::default());
        assert!(desktop.primary().is_none());
        assert!(desktop.monitor_for_rect(&rect).is_none());
        assert_eq!(desktop.clamp_rect_visible(&rect), rect);
    }
}
