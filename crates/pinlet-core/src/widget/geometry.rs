use crate::geometry::{saturating_position, PhysSize, ScreenRect};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ResizeEdge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Keeps the requested aspect ratio to the nearest pixel while anchoring the opposite edge
/// midpoint or corner. Each side remains at least `MIN_WIDGET_SIDE` pixels.
pub fn constrain_aspect(proposed: ScreenRect, edge: ResizeEdge, aspect: f32) -> ScreenRect {
    use ResizeEdge::*;

    let min_side = f64::from(MIN_WIDGET_SIDE);
    let max_side = f64::from(u32::MAX);
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        f64::from(aspect)
    } else if !proposed.is_empty() {
        f64::from(proposed.w) / f64::from(proposed.h)
    } else {
        1.0
    }
    .clamp(min_side / max_side, max_side / min_side);

    let width = f64::from(proposed.w);
    let height = f64::from(proposed.h);
    let requested_height = match edge {
        Left | Right => width / aspect,
        Top | Bottom => height,
        // Project the proposal onto the line w = aspect * h.
        TopLeft | TopRight | BottomLeft | BottomRight => {
            (aspect * width + height) / (aspect * aspect + 1.0)
        }
    };
    let max_height = max_side.min(max_side / aspect);
    let min_height = min_side.max(min_side / aspect).min(max_height);
    let height = requested_height.clamp(min_height, max_height);
    let w = pixels(height * aspect, MIN_WIDGET_SIDE);
    let h = pixels(height, MIN_WIDGET_SIDE);

    let x = match edge {
        Left | TopLeft | BottomLeft => proposed.right() - i64::from(w),
        Right | TopRight | BottomRight => i64::from(proposed.x),
        Top | Bottom => centered_origin(proposed.x, proposed.w, w),
    };
    let y = match edge {
        Top | TopLeft | TopRight => proposed.bottom() - i64::from(h),
        Bottom | BottomLeft | BottomRight => i64::from(proposed.y),
        Left | Right => centered_origin(proposed.y, proposed.h, h),
    };
    ScreenRect::new(saturating_position(x), saturating_position(y), w, h)
}

/// Applies wheel zoom in source-size units while preserving the integer-pixel center.
pub fn scaled_frame(current: ScreenRect, source: PhysSize, notches: i32, step: f32) -> ScreenRect {
    if source.is_empty() || notches == 0 || !step.is_finite() || step <= 0.0 {
        return current;
    }

    let current_scale = f64::from(current.w) / f64::from(source.w);
    let max_scale = 8.0_f64.min(f64::from(u32::MAX) / f64::from(source.w.max(source.h)));
    let scale = (current_scale + f64::from(notches) * f64::from(step)).clamp(0.1, max_scale);
    let w = pixels(f64::from(source.w) * scale, source.w.div_ceil(10));
    let h = pixels(f64::from(source.h) * scale, source.h.div_ceil(10));
    ScreenRect::new(
        saturating_position(centered_origin(current.x, current.w, w)),
        saturating_position(centered_origin(current.y, current.h, h)),
        w,
        h,
    )
}

pub const MIN_WIDGET_SIDE: u32 = 32;

fn centered_origin(origin: i32, previous_extent: u32, next_extent: u32) -> i64 {
    i64::from(origin) + i64::from(previous_extent / 2) - i64::from(next_extent / 2)
}

fn pixels(value: f64, min_side: u32) -> u32 {
    value
        .round()
        .clamp(f64::from(min_side), f64::from(u32::MAX)) as u32
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{ResizeEdge::*, *};

    const EDGES: [ResizeEdge; 8] = [
        Left,
        Right,
        Top,
        Bottom,
        TopLeft,
        TopRight,
        BottomLeft,
        BottomRight,
    ];

    #[test]
    fn side_resize_keeps_the_opposite_midpoint() {
        let original = ScreenRect::new(-200, -100, 160, 100);
        assert_eq!(
            constrain_aspect(original, Left, 2.0),
            ScreenRect::new(-200, -90, 160, 80)
        );
        assert_eq!(
            constrain_aspect(original, Right, 2.0),
            ScreenRect::new(-200, -90, 160, 80)
        );
        assert_eq!(
            constrain_aspect(original, Top, 2.0),
            ScreenRect::new(-220, -100, 200, 100)
        );
        assert_eq!(
            constrain_aspect(original, Bottom, 2.0),
            ScreenRect::new(-220, -100, 200, 100)
        );
    }

    #[test]
    fn corner_resize_uses_both_proposed_dimensions() {
        let proposal = ScreenRect::new(-300, -200, 103, 103);
        assert_eq!(
            constrain_aspect(proposal, TopLeft, 2.0),
            ScreenRect::new(-321, -159, 124, 62)
        );
    }

    #[test]
    fn all_eight_edges_keep_their_expected_anchor_on_a_negative_screen() {
        let proposed = ScreenRect::new(-205, -157, 180, 120);
        for (edge, expected) in [
            (Left, ScreenRect::new(-205, -142, 180, 90)),
            (Right, ScreenRect::new(-205, -142, 180, 90)),
            (Top, ScreenRect::new(-235, -157, 240, 120)),
            (Bottom, ScreenRect::new(-235, -157, 240, 120)),
            (TopLeft, ScreenRect::new(-217, -133, 192, 96)),
            (TopRight, ScreenRect::new(-205, -133, 192, 96)),
            (BottomLeft, ScreenRect::new(-217, -157, 192, 96)),
            (BottomRight, ScreenRect::new(-205, -157, 192, 96)),
        ] {
            assert_eq!(constrain_aspect(proposed, edge, 2.0), expected);
        }
    }

    #[test]
    fn zoom_clamps_both_dimensions_after_a_free_resize() {
        let frame = ScreenRect::new(-97, -31, 192, 240);
        let source = PhysSize::new(103, 53);
        let low = scaled_frame(frame, source, i32::MIN, 0.10);
        let high = scaled_frame(frame, source, i32::MAX, 0.10);
        assert_eq!(low.size(), PhysSize::new(11, 6));
        assert_eq!(high.size(), PhysSize::new(824, 424));
        assert_eq!(low.center(), frame.center());
        assert_eq!(high.center(), frame.center());
    }

    #[test]
    fn aspect_minimum_and_extremes_are_safe() {
        let small = ScreenRect::new(-10, 10, 1, 1);
        assert_eq!(
            constrain_aspect(small, Right, 4.0).size(),
            PhysSize::new(128, 32)
        );
        assert_eq!(
            constrain_aspect(small, Bottom, 0.25).size(),
            PhysSize::new(32, 128)
        );
        assert_eq!(
            constrain_aspect(small, Right, f32::NAN).size(),
            PhysSize::new(32, 32)
        );
        let extreme = ScreenRect::new(i32::MAX, i32::MIN, u32::MAX, u32::MAX);
        for aspect in [f32::MIN_POSITIVE, f32::MAX, f32::INFINITY] {
            let rect = constrain_aspect(extreme, BottomLeft, aspect);
            assert!(rect.w >= MIN_WIDGET_SIDE && rect.h >= MIN_WIDGET_SIDE);
        }
    }

    #[test]
    fn wheel_zoom_keeps_center_and_clamps_the_scale() {
        let frame = ScreenRect::new(-2560, -900, 200, 100);
        let source = frame.size();
        assert_eq!(
            scaled_frame(frame, source, 1, 0.10),
            ScreenRect::new(-2570, -905, 220, 110)
        );
        assert_eq!(
            scaled_frame(frame, source, i32::MIN, 0.10).size(),
            PhysSize::new(20, 10)
        );
        assert_eq!(
            scaled_frame(frame, source, i32::MAX, 0.10).size(),
            PhysSize::new(1600, 800)
        );
        assert_eq!(scaled_frame(frame, source, 0, 0.10), frame);
        assert_eq!(scaled_frame(frame, source, 1, f32::NAN), frame);
        assert_eq!(scaled_frame(frame, PhysSize::new(0, 10), 1, 0.10), frame);

        let odd = ScreenRect::new(-50, -60, 103, 53);
        let grown = scaled_frame(odd, odd.size(), 1, 0.10);
        assert_eq!(grown.center(), odd.center());
        let large = ScreenRect::new(i32::MIN, i32::MIN, u32::MAX, u32::MAX / 2);
        assert_eq!(scaled_frame(large, large.size(), i32::MAX, 1.0), large);
    }

    proptest! {
        #[test]
        fn aspect_constrained_resize_anchors_the_opposite_side(
            x in -4000i32..4000,
            y in -4000i32..4000,
            w in 0u32..1000,
            h in 0u32..1000,
            edge in prop::sample::select(EDGES.to_vec()),
            ratio in 0.2f32..5.0,
        ) {
            let proposed = ScreenRect::new(x, y, w, h);
            let result = constrain_aspect(proposed, edge, ratio);
            prop_assert!(result.w >= MIN_WIDGET_SIDE && result.h >= MIN_WIDGET_SIDE);
            let ratio = f64::from(ratio);
            let aspect_error = (f64::from(result.w) - f64::from(result.h) * ratio).abs();
            prop_assert!(aspect_error <= (1.0 + ratio) / 2.0 + 0.000_001);
            match edge {
                Left | TopLeft | BottomLeft => prop_assert_eq!(result.right(), proposed.right()),
                Right | TopRight | BottomRight => prop_assert_eq!(result.x, proposed.x),
                Top | Bottom => prop_assert_eq!(result.center().x, proposed.center().x),
            }
            match edge {
                Top | TopLeft | TopRight => prop_assert_eq!(result.bottom(), proposed.bottom()),
                Bottom | BottomLeft | BottomRight => prop_assert_eq!(result.y, proposed.y),
                Left | Right => prop_assert_eq!(result.center().y, proposed.center().y),
            }
        }

        #[test]
        fn wheel_zoom_respects_pixel_bounds_and_center(
            w in 1u32..2000,
            h in 1u32..2000,
            notches in any::<i32>(),
            step in 0.001f32..0.25,
        ) {
            let frame = ScreenRect::new(-2560, -900, w, h);
            let result = scaled_frame(frame, frame.size(), notches, step);
            prop_assert_eq!(result.center(), frame.center());
            prop_assert!((w.div_ceil(10)..=w * 8).contains(&result.w));
            prop_assert!((h.div_ceil(10)..=h * 8).contains(&result.h));
            let width_scale = f64::from(result.w) / f64::from(w);
            let height_scale = f64::from(result.h) / f64::from(h);
            prop_assert!((width_scale - height_scale).abs() <= 1.0 / f64::from(w) + 1.0 / f64::from(h));
        }
    }
}
