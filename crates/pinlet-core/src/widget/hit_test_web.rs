use crate::{
    geometry::{PhysPoint, PhysSize},
    web::input_mode::WebInputMode,
};

use super::{hit_test, HitMetrics, HitZone, Interaction};

/// The existing Locked zone maps to HTCLIENT. Actual geometry locking remains
/// the responsibility of the caller's Interaction value.
pub fn hit_test_web(
    size: PhysSize,
    point: PhysPoint,
    metrics: HitMetrics,
    interaction: Interaction,
    mode: WebInputMode,
    alt: bool,
) -> HitZone {
    match hit_test(size, point, metrics, interaction) {
        HitZone::Body if mode == WebInputMode::Interactive && !alt => HitZone::Locked,
        zone => zone,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HitZone::*;
    use WebInputMode::{Interactive, Pin};

    const SIZE: PhysSize = PhysSize::new(100, 80);
    const METRICS: HitMetrics = HitMetrics {
        edge_px: 6,
        corner_px: 14,
    };

    fn hit(x: i32, y: i32, mode: WebInputMode, alt: bool) -> HitZone {
        hit_test_web(
            SIZE,
            PhysPoint { x, y },
            METRICS,
            Interaction::Normal,
            mode,
            alt,
        )
    }

    #[test]
    fn ht01_pin_keeps_v1_hit_test_even_with_alt() {
        for x in 0..100 {
            for y in 0..80 {
                assert_eq!(
                    hit(x, y, Pin, true),
                    hit_test(SIZE, PhysPoint { x, y }, METRICS, Interaction::Normal)
                );
            }
        }
    }

    #[test]
    fn ht02_interactive_body_is_client() {
        assert_eq!(hit(50, 40, Interactive, false), Locked);
    }

    #[test]
    fn ht03_interactive_edges_resize() {
        for (x, y, zone) in [
            (0, 40, Left),
            (99, 40, Right),
            (50, 0, Top),
            (50, 79, Bottom),
        ] {
            assert_eq!(hit(x, y, Interactive, false), zone);
        }
    }

    #[test]
    fn ht04_interactive_corners_resize() {
        for (x, y, zone) in [
            (0, 0, TopLeft),
            (99, 0, TopRight),
            (0, 79, BottomLeft),
            (99, 79, BottomRight),
        ] {
            assert_eq!(hit(x, y, Interactive, true), zone);
        }
    }

    #[test]
    fn ht05_alt_body_is_caption() {
        assert_eq!(hit(50, 40, Interactive, true), Body);
    }

    #[test]
    fn ht06_small_windows_keep_a_client_pixel() {
        assert_eq!(
            hit_test_web(
                PhysSize::new(3, 3),
                PhysPoint { x: 1, y: 1 },
                METRICS,
                Interaction::Normal,
                Interactive,
                false
            ),
            Locked
        );
    }

    #[test]
    fn ht07_locked_interaction_stays_client_even_at_edges() {
        assert_eq!(
            hit_test_web(
                SIZE,
                PhysPoint { x: 0, y: 0 },
                METRICS,
                Interaction::Locked,
                Interactive,
                true
            ),
            Locked
        );
    }

    #[test]
    fn ht08_click_through_takes_precedence_over_mode() {
        assert_eq!(
            hit_test_web(
                SIZE,
                PhysPoint { x: 50, y: 40 },
                METRICS,
                Interaction::ClickThrough,
                Interactive,
                false
            ),
            Passthrough
        );
    }
}
