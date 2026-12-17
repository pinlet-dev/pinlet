use crate::Easing;

#[derive(Clone, Debug, PartialEq)]
pub struct Keyframe<T> {
    pub at_ms: u32,
    pub value: T,
    /// Easing for the segment arriving at this keyframe.
    pub easing: Easing,
}

impl<T> Keyframe<T> {
    pub const fn new(at_ms: u32, value: T, easing: Easing) -> Self {
        Self {
            at_ms,
            value,
            easing,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Timeline<T> {
    keyframes: Vec<Keyframe<T>>,
}

impl<T: Clone> Timeline<T> {
    /// Sorts keyframes by elapsed time, retaining input order for equal timestamps.
    pub fn new(mut keyframes: Vec<Keyframe<T>>) -> Self {
        keyframes.sort_by_key(|keyframe| keyframe.at_ms);
        Self { keyframes }
    }

    /// Samples at the elapsed time, holding the endpoint values outside the timeline.
    /// The final keyframe at a shared timestamp wins.
    pub fn sample(&self, elapsed_ms: u32, interpolate: impl FnOnce(&T, &T, f32) -> T) -> Option<T> {
        sample_keyframes(&self.keyframes, f64::from(elapsed_ms), interpolate)
    }
}

pub(crate) fn sample_keyframes<T: Clone>(
    keyframes: &[Keyframe<T>],
    elapsed_ms: f64,
    interpolate: impl FnOnce(&T, &T, f32) -> T,
) -> Option<T> {
    let upper = keyframes.partition_point(|keyframe| f64::from(keyframe.at_ms) <= elapsed_ms);
    if upper == 0 {
        return keyframes.first().map(|keyframe| keyframe.value.clone());
    }
    let from = &keyframes[upper - 1];
    if elapsed_ms == f64::from(from.at_ms) {
        return Some(from.value.clone());
    }
    let Some(to) = keyframes.get(upper) else {
        return Some(from.value.clone());
    };
    let span = f64::from(to.at_ms - from.at_ms);
    let progress = (elapsed_ms - f64::from(from.at_ms)) / span;
    Some(interpolate(
        &from.value,
        &to.value,
        to.easing.sample(progress as f32),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lerp(a: &f32, b: &f32, t: f32) -> f32 {
        a + (b - a) * t
    }

    #[test]
    fn samples_with_incoming_easing_and_holds_endpoints() {
        let timeline = Timeline::new(vec![
            Keyframe::new(110, 8.0, Easing::EaseInQuad),
            Keyframe::new(10, 0.0, Easing::Linear),
        ]);
        assert_eq!(timeline.sample(0, lerp), Some(0.0));
        assert_eq!(timeline.sample(10, lerp), Some(0.0));
        assert_eq!(timeline.sample(60, lerp), Some(2.0));
        assert_eq!(timeline.sample(110, lerp), Some(8.0));
        assert_eq!(timeline.sample(150, lerp), Some(8.0));
    }

    #[test]
    fn shared_timestamps_snap_to_the_last_keyframe() {
        let timeline = Timeline::new(vec![
            Keyframe::new(10, 0.0, Easing::Linear),
            Keyframe::new(10, 3.0, Easing::Linear),
            Keyframe::new(20, 7.0, Easing::Linear),
        ]);
        assert_eq!(timeline.sample(10, lerp), Some(3.0));
        assert_eq!(timeline.sample(15, lerp), Some(5.0));
        assert_eq!(Timeline::new(Vec::new()).sample(0, lerp), None);
    }
}
