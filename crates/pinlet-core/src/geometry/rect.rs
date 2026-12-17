use serde::{Deserialize, Serialize};

use super::{PhysPoint, PhysSize};

/// An axis-aligned rectangle in virtual-desktop physical pixels.
/// Right and bottom are exclusive.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl ScreenRect {
    pub const fn new(x: i32, y: i32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }

    /// Normalizes two corners regardless of drag direction.
    pub fn from_corners(a: PhysPoint, b: PhysPoint) -> Self {
        Self::new(
            a.x.min(b.x),
            a.y.min(b.y),
            a.x.abs_diff(b.x),
            a.y.abs_diff(b.y),
        )
    }

    pub fn right(&self) -> i64 {
        i64::from(self.x) + i64::from(self.w)
    }

    pub fn bottom(&self) -> i64 {
        i64::from(self.y) + i64::from(self.h)
    }

    pub fn size(&self) -> PhysSize {
        PhysSize::new(self.w, self.h)
    }

    pub fn origin(&self) -> PhysPoint {
        PhysPoint {
            x: self.x,
            y: self.y,
        }
    }

    pub fn center(&self) -> PhysPoint {
        PhysPoint {
            x: saturating_position(i64::from(self.x) + i64::from(self.w / 2)),
            y: saturating_position(i64::from(self.y) + i64::from(self.h / 2)),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.size().is_empty()
    }

    pub fn area(&self) -> u64 {
        self.size().area()
    }

    pub fn contains_point(&self, p: PhysPoint) -> bool {
        p.x >= self.x
            && p.y >= self.y
            && i64::from(p.x) < self.right()
            && i64::from(p.y) < self.bottom()
    }

    /// Checks both intervals, including the position of a zero-sized interval.
    pub fn contains_rect(&self, r: &ScreenRect) -> bool {
        r.x >= self.x && r.y >= self.y && r.right() <= self.right() && r.bottom() <= self.bottom()
    }

    pub fn intersect(&self, o: &ScreenRect) -> Option<ScreenRect> {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let w = u32::try_from(self.right().min(o.right()) - i64::from(x)).ok()?;
        let h = u32::try_from(self.bottom().min(o.bottom()) - i64::from(y)).ok()?;
        let rect = Self::new(x, y, w, h);
        (!rect.is_empty()).then_some(rect)
    }

    /// Bounds both nonempty rectangles. An unrepresentable span saturates at `u32::MAX`.
    pub fn union(&self, o: &ScreenRect) -> ScreenRect {
        match (self.is_empty(), o.is_empty()) {
            (true, true) => Self::default(),
            (true, false) => *o,
            (false, true) => *self,
            (false, false) => {
                let x = self.x.min(o.x);
                let y = self.y.min(o.y);
                let w =
                    u32::try_from(self.right().max(o.right()) - i64::from(x)).unwrap_or(u32::MAX);
                let h =
                    u32::try_from(self.bottom().max(o.bottom()) - i64::from(y)).unwrap_or(u32::MAX);
                Self::new(x, y, w, h)
            }
        }
    }

    pub fn translate(&self, dx: i32, dy: i32) -> ScreenRect {
        Self::new(
            self.x.saturating_add(dx),
            self.y.saturating_add(dy),
            self.w,
            self.h,
        )
    }

    /// Expresses the rectangle relative to a monitor or window origin.
    pub fn to_local(&self, origin: PhysPoint) -> ScreenRect {
        Self::new(
            self.x.saturating_sub(origin.x),
            self.y.saturating_sub(origin.y),
            self.w,
            self.h,
        )
    }

    /// Moves the rectangle into `bounds`, shrinking only axes that cannot fit.
    pub fn clamp_inside(&self, bounds: &ScreenRect) -> ScreenRect {
        let w = self.w.min(bounds.w);
        let h = self.h.min(bounds.h);
        let x = i64::from(self.x).clamp(i64::from(bounds.x), bounds.right() - i64::from(w));
        let y = i64::from(self.y).clamp(i64::from(bounds.y), bounds.bottom() - i64::from(h));
        // The input origin and lower bounds fit in i32. Clamping cannot move above i32::MAX.
        Self::new(x as i32, y as i32, w, h)
    }
}

pub(crate) fn saturating_position(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn negative_origin_and_exclusive_edges() {
        let left = ScreenRect::new(-2560, -120, 2560, 1440);
        let primary = ScreenRect::new(0, 0, 1920, 1080);
        assert!(left.contains_point(PhysPoint { x: -2560, y: -120 }));
        assert!(left.contains_point(PhysPoint { x: -1, y: 1319 }));
        assert!(!left.contains_point(PhysPoint { x: 0, y: 0 }));
        assert!(!left.contains_point(PhysPoint { x: -1, y: 1320 }));
        assert_eq!(left.intersect(&primary), None);
        assert_eq!(
            left.union(&primary),
            ScreenRect::new(-2560, -120, 4480, 1440)
        );
        assert_eq!(
            left.intersect(&ScreenRect::new(-1, 0, 2, 5)),
            Some(ScreenRect::new(-1, 0, 1, 5))
        );
    }

    #[test]
    fn full_coordinate_range_and_saturation() {
        let low = PhysPoint {
            x: i32::MIN,
            y: i32::MIN,
        };
        let high = PhysPoint {
            x: i32::MAX,
            y: i32::MAX,
        };
        let rect = ScreenRect::from_corners(high, low);
        assert_eq!(rect.size(), PhysSize::new(u32::MAX, u32::MAX));
        assert_eq!(rect.center(), PhysPoint { x: -1, y: -1 });

        let beyond = ScreenRect::new(i32::MAX, i32::MAX, u32::MAX, u32::MAX);
        assert_eq!(beyond.right(), i64::from(i32::MAX) + i64::from(u32::MAX));
        assert_eq!(beyond.center(), high);
        assert_eq!(rect.union(&beyond), rect);
        assert_eq!(beyond.translate(1, 1), beyond);
        assert_eq!(beyond.to_local(low).origin(), high);
        assert_eq!(rect.to_local(high).origin(), low);
    }

    #[test]
    fn local_and_clamp_only_adjust_required_axes() {
        let bounds = ScreenRect::new(-2560, -600, 2560, 1080);
        let local = ScreenRect::new(-2550, -580, 20, 30).to_local(bounds.origin());
        assert_eq!(local, ScreenRect::new(10, 20, 20, 30));
        assert_eq!(
            ScreenRect::new(-2700, 470, 100, 40).clamp_inside(&bounds),
            ScreenRect::new(-2560, 440, 100, 40)
        );
        assert_eq!(
            ScreenRect::new(-2000, 0, 4000, 200).clamp_inside(&bounds),
            ScreenRect::new(-2560, 0, 2560, 200)
        );
    }

    fn arbitrary_rect() -> impl Strategy<Value = ScreenRect> {
        any::<(i32, i32, u32, u32)>().prop_map(|(x, y, w, h)| ScreenRect::new(x, y, w, h))
    }

    proptest! {
        #[test]
        fn corners_are_order_independent(a in any::<(i32, i32)>(), b in any::<(i32, i32)>()) {
            let a = PhysPoint { x: a.0, y: a.1 };
            let b = PhysPoint { x: b.0, y: b.1 };
            let rect = ScreenRect::from_corners(a, b);
            prop_assert_eq!(rect, ScreenRect::from_corners(b, a));
            prop_assert_eq!(rect.origin(), PhysPoint { x: a.x.min(b.x), y: a.y.min(b.y) });
            prop_assert_eq!(rect.right(), i64::from(a.x.max(b.x)));
            prop_assert_eq!(rect.bottom(), i64::from(a.y.max(b.y)));
        }

        #[test]
        fn intersection_is_commutative_and_contained(a in arbitrary_rect(), b in arbitrary_rect()) {
            let overlap = a.intersect(&b);
            prop_assert_eq!(overlap, b.intersect(&a));
            if let Some(overlap) = overlap {
                prop_assert!(!overlap.is_empty());
                prop_assert!(a.contains_rect(&overlap));
                prop_assert!(b.contains_rect(&overlap));
            } else {
                prop_assert!(
                    a.right().min(b.right()) <= i64::from(a.x.max(b.x))
                        || a.bottom().min(b.bottom()) <= i64::from(a.y.max(b.y))
                );
            }
        }

        #[test]
        fn clamp_is_contained_and_preserves_fitting_dimensions(
            rect in arbitrary_rect(),
            bounds in arbitrary_rect(),
        ) {
            let clamped = rect.clamp_inside(&bounds);
            prop_assert!(bounds.contains_rect(&clamped));
            prop_assert_eq!(clamped.size(), PhysSize::new(rect.w.min(bounds.w), rect.h.min(bounds.h)));
            prop_assert_eq!(clamped, clamped.clamp_inside(&bounds));
        }
    }
}
