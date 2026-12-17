/// An easing curve over normalized time.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Easing {
    Linear,
    EaseOutCubic,
    EaseInQuad,
    EaseOutQuart,
    CubicBezier(f32, f32, f32, f32),
}

impl Easing {
    /// Samples a normalized curve. Nonfinite Bézier control points fall back to linear easing.
    pub fn sample(self, progress: f32) -> f32 {
        let x = if progress.is_nan() {
            0.0
        } else {
            progress.clamp(0.0, 1.0)
        };
        if x == 0.0 || x == 1.0 {
            return x;
        }
        match self {
            Self::Linear => x,
            Self::EaseOutCubic => 1.0 - (1.0 - x).powi(3),
            Self::EaseInQuad => x * x,
            Self::EaseOutQuart => 1.0 - (1.0 - x).powi(4),
            Self::CubicBezier(x1, y1, x2, y2) => {
                let controls = [x1, y1, x2, y2];
                if !controls.iter().all(|point| point.is_finite()) {
                    return x;
                }
                let [x1, y1, x2, y2] = controls.map(|point| f64::from(point.clamp(0.0, 1.0)));
                let parameter = solve_x(f64::from(x), x1, x2);
                cubic(parameter, y1, y2).clamp(0.0, 1.0) as f32
            }
        }
    }
}

fn solve_x(target: f64, x1: f64, x2: f64) -> f64 {
    const ITERATIONS: usize = 8;
    let (mut low, mut high) = (0.0, 1.0);
    let mut t = target;
    for _ in 0..ITERATIONS {
        let error = cubic(t, x1, x2) - target;
        if error.abs() <= 1e-12 {
            return t;
        }
        if error < 0.0 {
            low = t;
        } else {
            high = t;
        }
        let slope = derivative(t, x1, x2);
        if slope > 1e-10 {
            let next = t - error / slope;
            if low < next && next < high {
                t = next;
                continue;
            }
        }
        t = (low + high) * 0.5;
    }

    for _ in 0..ITERATIONS {
        let mid = (low + high) * 0.5;
        if cubic(mid, x1, x2) < target {
            low = mid;
        } else {
            high = mid;
        }
    }
    let x_low = cubic(low, x1, x2);
    let span = cubic(high, x1, x2) - x_low;
    if span > 0.0 {
        low + (high - low) * ((target - x_low) / span).clamp(0.0, 1.0)
    } else {
        low
    }
}

fn cubic(t: f64, p1: f64, p2: f64) -> f64 {
    let complement = 1.0 - t;
    3.0 * complement * complement * t * p1 + 3.0 * complement * t * t * p2 + t * t * t
}

fn derivative(t: f64, p1: f64, p2: f64) -> f64 {
    let complement = 1.0 - t;
    3.0 * (complement * complement * p1 + 2.0 * complement * t * (p2 - p1) + t * t * (1.0 - p2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easings_have_exact_endpoints_and_are_monotone() {
        for easing in [
            Easing::Linear,
            Easing::EaseOutCubic,
            Easing::EaseInQuad,
            Easing::EaseOutQuart,
            Easing::CubicBezier(0.65, 0.0, 0.35, 1.0),
            Easing::CubicBezier(1.0, 0.0, 0.0, 1.0),
        ] {
            assert_eq!(easing.sample(0.0), 0.0);
            assert_eq!(easing.sample(1.0), 1.0);
            let mut previous = 0.0;
            for step in 1..=1000 {
                let value = easing.sample(step as f32 / 1000.0);
                assert!(
                    value >= previous,
                    "{easing:?} at {step}: {value} < {previous}"
                );
                previous = value;
            }
        }
    }

    #[test]
    fn bezier_solves_for_time_instead_of_using_time_as_the_parameter() {
        let ease = Easing::CubicBezier(0.25, 0.1, 0.25, 1.0);
        assert!((ease.sample(0.5) - 0.802_403).abs() < 0.000_01);
        let flat_x = Easing::CubicBezier(1.0, 0.0, 0.0, 1.0);
        assert!((flat_x.sample(0.500_001) - 0.509_490_9).abs() < 0.000_1);
        assert_eq!(
            Easing::CubicBezier(f32::NAN, 0.0, 0.0, 1.0).sample(0.25),
            0.25
        );
    }
}
