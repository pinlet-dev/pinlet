use crate::geometry::{PhysPoint, PhysSize};

use super::Interaction;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HitZone {
    Body,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Locked,
    Passthrough,
}

#[derive(Copy, Clone, Debug)]
pub struct HitMetrics {
    pub edge_px: u32,
    pub corner_px: u32,
}

/// Hit-tests client-local physical pixels. Corner zones win over edge zones.
/// A short axis disables its corner zone and always leaves room for the body.
pub fn hit_test(size: PhysSize, p: PhysPoint, m: HitMetrics, i: Interaction) -> HitZone {
    match i {
        Interaction::Locked => return HitZone::Locked,
        Interaction::ClickThrough => return HitZone::Passthrough,
        Interaction::Normal => {}
    }
    let (Ok(x), Ok(y)) = (u32::try_from(p.x), u32::try_from(p.y)) else {
        return HitZone::Body;
    };
    if x >= size.w || y >= size.h {
        return HitZone::Body;
    }

    let (left, dx) = nearest_side(x, size.w);
    let (top, dy) = nearest_side(y, size.h);
    if m.corner_px <= size.w / 3
        && m.corner_px <= size.h / 3
        && dx < m.corner_px
        && dy < m.corner_px
    {
        return match (left, top) {
            (true, true) => HitZone::TopLeft,
            (false, true) => HitZone::TopRight,
            (true, false) => HitZone::BottomLeft,
            (false, false) => HitZone::BottomRight,
        };
    }

    let hit_x = dx < m.edge_px.min((size.w - 1) / 2);
    let hit_y = dy < m.edge_px.min((size.h - 1) / 2);
    if hit_x && (!hit_y || dx <= dy) {
        if left {
            HitZone::Left
        } else {
            HitZone::Right
        }
    } else if hit_y {
        if top {
            HitZone::Top
        } else {
            HitZone::Bottom
        }
    } else {
        HitZone::Body
    }
}

fn nearest_side(position: u32, extent: u32) -> (bool, u32) {
    let trailing = extent - 1 - position;
    (position <= trailing, position.min(trailing))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const METRICS: HitMetrics = HitMetrics {
        edge_px: 6,
        corner_px: 14,
    };

    #[test]
    fn corners_win_and_edge_thresholds_are_exclusive() {
        let size = PhysSize::new(100, 80);
        for (x, y, expected) in [
            (0, 0, HitZone::TopLeft),
            (99, 0, HitZone::TopRight),
            (0, 79, HitZone::BottomLeft),
            (99, 79, HitZone::BottomRight),
            (13, 13, HitZone::TopLeft),
            (14, 13, HitZone::Body),
            (5, 40, HitZone::Left),
            (6, 40, HitZone::Body),
            (99, 40, HitZone::Right),
            (50, 5, HitZone::Top),
            (50, 79, HitZone::Bottom),
        ] {
            assert_eq!(
                hit_test(size, PhysPoint { x, y }, METRICS, Interaction::Normal),
                expected
            );
        }
    }

    #[test]
    fn small_axes_disable_corners_without_losing_the_body() {
        for (w, h) in [(40, 40), (40, 80), (80, 40)] {
            assert_eq!(
                hit_test(
                    PhysSize::new(w, h),
                    PhysPoint { x: 20, y: 20 },
                    METRICS,
                    Interaction::Normal
                ),
                HitZone::Body
            );
            assert_eq!(
                hit_test(
                    PhysSize::new(w, h),
                    PhysPoint { x: 0, y: 1 },
                    METRICS,
                    Interaction::Normal
                ),
                HitZone::Left
            );
            assert_eq!(
                hit_test(
                    PhysSize::new(w, h),
                    PhysPoint { x: 1, y: 0 },
                    METRICS,
                    Interaction::Normal
                ),
                HitZone::Top
            );
        }
        assert_eq!(
            hit_test(
                PhysSize::new(42, 42),
                PhysPoint { x: 0, y: 0 },
                METRICS,
                Interaction::Normal
            ),
            HitZone::TopLeft
        );
    }

    #[test]
    fn input_modes_override_resize_and_out_of_bounds_is_safe() {
        let size = PhysSize::new(100, 100);
        let corner = PhysPoint { x: 1, y: 1 };
        assert_eq!(
            hit_test(size, corner, METRICS, Interaction::Locked),
            HitZone::Locked
        );
        assert_eq!(
            hit_test(size, corner, METRICS, Interaction::ClickThrough),
            HitZone::Passthrough
        );
        for p in [PhysPoint { x: -1, y: 0 }, PhysPoint { x: 100, y: 0 }] {
            assert_eq!(
                hit_test(size, p, METRICS, Interaction::Normal),
                HitZone::Body
            );
        }
    }

    proptest! {
        #[test]
        fn enabled_corner_zones_take_priority_on_every_side(
            corner_px in 1u32..128,
            edge_px in 1u32..256,
            extra in any::<(u8, u8)>(),
            offset in any::<(u8, u8)>(),
        ) {
            let size = PhysSize::new(3 * corner_px + u32::from(extra.0), 3 * corner_px + u32::from(extra.1));
            let x = u32::from(offset.0) % corner_px;
            let y = u32::from(offset.1) % corner_px;
            let metrics = HitMetrics { edge_px, corner_px };
            for (x, y, expected) in [
                (x, y, HitZone::TopLeft),
                (size.w - 1 - x, y, HitZone::TopRight),
                (x, size.h - 1 - y, HitZone::BottomLeft),
                (size.w - 1 - x, size.h - 1 - y, HitZone::BottomRight),
            ] {
                let p = PhysPoint { x: x as i32, y: y as i32 };
                prop_assert_eq!(hit_test(size, p, metrics, Interaction::Normal), expected);
            }
        }

        #[test]
        fn even_extreme_metrics_leave_a_body_pixel(
            w in 1u32..=u32::MAX,
            h in 1u32..=u32::MAX,
            edge_px in any::<u32>(),
            corner_px in any::<u32>(),
        ) {
            let size = PhysSize::new(w, h);
            let center = PhysPoint { x: (w / 2) as i32, y: (h / 2) as i32 };
            let metrics = HitMetrics { edge_px, corner_px };
            prop_assert_eq!(hit_test(size, center, metrics, Interaction::Normal), HitZone::Body);
            prop_assert_eq!(hit_test(size, center, metrics, Interaction::Locked), HitZone::Locked);
            prop_assert_eq!(
                hit_test(size, center, metrics, Interaction::ClickThrough),
                HitZone::Passthrough
            );
        }
    }
}
