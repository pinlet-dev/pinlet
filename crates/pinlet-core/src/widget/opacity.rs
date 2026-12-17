use serde::{Deserialize, Deserializer, Serialize};

/// Window opacity in `0.20..=1.00`. NaN is replaced by full opacity.
#[derive(Copy, Clone, Debug, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Opacity(#[serde(deserialize_with = "deserialize_value")] f32);

impl Opacity {
    pub const MIN: f32 = 0.20;
    pub const MAX: f32 = 1.00;
    pub const DEFAULT_STEP: f32 = 0.05;

    pub fn new(v: f32) -> Self {
        if v.is_nan() {
            Self::default()
        } else {
            Self(v.clamp(Self::MIN, Self::MAX))
        }
    }

    pub fn get(self) -> f32 {
        self.0
    }

    /// Positive notches increase opacity. The result snaps to the nearest hundredth.
    pub fn stepped(self, notches: i32, step: f32) -> Self {
        let step = if step.is_finite() && step >= 0.0 {
            step
        } else {
            Self::DEFAULT_STEP
        };
        let value = f64::from(self.0) + f64::from(notches) * f64::from(step);
        let clamped = value.clamp(f64::from(Self::MIN), f64::from(Self::MAX));
        Self::new(((clamped * 100.0).round() / 100.0) as f32)
    }
}

impl Default for Opacity {
    fn default() -> Self {
        Self(Self::MAX)
    }
}

fn deserialize_value<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: Deserializer<'de>,
{
    f32::deserialize(deserializer).map(|value| Opacity::new(value).get())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn steps_snap_to_hundredths_without_drift() {
        let start = Opacity::new(0.50);
        let up = start.stepped(1, Opacity::DEFAULT_STEP);
        assert_eq!(up.get(), 0.55);
        assert_eq!(up.stepped(-1, Opacity::DEFAULT_STEP), start);
        assert_eq!(start.stepped(5, 0.02).get(), 0.60);
        assert_eq!(Opacity::new(0.553).stepped(0, 0.05).get(), 0.55);

        let mut value = start;
        for _ in 0..100 {
            value = value.stepped(1, 0.05).stepped(-1, 0.05);
        }
        assert_eq!(value, start);
    }

    #[test]
    fn invalid_inputs_are_normalized_at_construction_and_deserialization() {
        use serde::de::value::{Error, F32Deserializer};

        assert_eq!(Opacity::new(f32::NAN), Opacity::default());
        assert_eq!(
            Opacity::deserialize(F32Deserializer::<Error>::new(f32::NAN)).unwrap(),
            Opacity::default()
        );
        assert_eq!(Opacity::new(f32::INFINITY).get(), 1.0);
        assert_eq!(Opacity::new(f32::NEG_INFINITY).get(), 0.20);
        assert_eq!(Opacity::new(0.5).stepped(1, -0.05).get(), 0.55);
        assert_eq!(Opacity::new(0.5).stepped(1, f32::NAN).get(), 0.55);
        assert_eq!(serde_json::from_str::<Opacity>("0.01").unwrap().get(), 0.20);
        assert_eq!(serde_json::from_str::<Opacity>("2.0").unwrap().get(), 1.0);
        assert_eq!(serde_json::to_value(Opacity::new(0.50)).unwrap(), 0.50);
    }

    proptest! {
        #[test]
        fn opacity_is_bounded_and_snapped_for_any_notches(
            initial in any::<f32>(),
            step in any::<f32>(),
            notches in any::<i32>(),
        ) {
            let start = Opacity::new(initial);
            let value = start.stepped(notches, step).get();
            prop_assert!((Opacity::MIN..=Opacity::MAX).contains(&start.get()));
            prop_assert!((Opacity::MIN..=Opacity::MAX).contains(&value));
            prop_assert_eq!(value, (value * 100.0).round() / 100.0);
            prop_assert!(value <= start.stepped(notches.saturating_add(1), step).get());
        }
    }
}
