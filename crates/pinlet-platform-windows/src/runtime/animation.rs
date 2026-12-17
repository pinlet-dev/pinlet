use std::time::{Duration, Instant};

/// One display-bound entry in the UI loop's animation schedule.
pub(crate) struct FrameCadence {
    period: Duration,
    next: Instant,
}

impl FrameCadence {
    pub(crate) fn new(now: Instant, hz: f32) -> Self {
        let mut cadence = Self {
            period: Duration::ZERO,
            next: now,
        };
        cadence.set_rate(now, hz);
        cadence
    }

    pub(crate) fn set_rate(&mut self, now: Instant, hz: f32) {
        let hz = if hz.is_finite() && hz >= 20.0 {
            hz.min(1_000.0)
        } else {
            60.0
        };
        let period = Duration::from_secs_f64(1.0 / f64::from(hz));
        if self.period != period {
            self.period = period;
            self.next = now;
        }
    }

    pub(crate) fn deadline(&self) -> Instant {
        self.next
    }

    pub(crate) fn advance(&mut self, now: Instant) {
        if now >= self.next {
            let period = self.period.as_nanos();
            let phase = now.duration_since(self.next).as_nanos() % period;
            self.next = now + Duration::from_nanos((period - phase) as u64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_frames_skip_missed_intervals_and_keep_the_display_phase() {
        let start = Instant::now();
        let mut clock = FrameCadence::new(start, 100.0);
        let ms = |value| start + Duration::from_millis(value);
        clock.advance(start);
        assert_eq!(clock.deadline(), ms(10));
        clock.advance(ms(34));
        assert_eq!(clock.deadline(), ms(40));
        clock.advance(ms(35));
        assert_eq!(clock.deadline(), ms(40));
        clock.set_rate(ms(38), 50.0);
        clock.advance(ms(38));
        assert_eq!(clock.deadline(), ms(58));
    }
}
