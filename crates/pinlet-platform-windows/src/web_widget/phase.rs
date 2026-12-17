use std::time::{Duration, Instant};

use pinlet_platform::web::{WebEngineState, WebError};

pub(super) const CREATION_TIMEOUT: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum EnginePhaseMachine {
    #[default]
    Cold,
    Warming(Instant),
    Warm,
    Draining(Instant),
    Closing,
    Failed(Instant),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Acquire {
    Start,
    Wait,
    Reuse,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PhaseTimeout {
    Environment,
    Teardown,
    Retry,
}

impl EnginePhaseMachine {
    pub fn acquire(&mut self, now: Instant, leases: usize, max: u32) -> Result<Acquire, WebError> {
        if leases >= max as usize {
            return Err(WebError::LimitReached(max));
        }
        Ok(match *self {
            Self::Cold | Self::Failed(_) => {
                *self = Self::Warming(now + CREATION_TIMEOUT);
                Acquire::Start
            }
            Self::Warming(_) | Self::Closing => Acquire::Wait,
            Self::Warm | Self::Draining(_) => {
                *self = Self::Warm;
                Acquire::Reuse
            }
        })
    }

    pub fn environment_ready(&mut self) {
        *self = Self::Warm;
    }

    pub fn fail(&mut self, now: Instant) {
        *self = Self::Failed(now + RETRY);
    }

    pub fn reconcile(&mut self, now: Instant, leases: usize, idle: Duration) {
        if *self == Self::Warm && leases == 0 {
            *self = Self::Draining(now + idle);
        }
    }

    pub fn tick(&mut self, now: Instant) -> Option<PhaseTimeout> {
        if self.deadline()? > now {
            return None;
        }
        match *self {
            Self::Warming(_) => Some(PhaseTimeout::Environment),
            Self::Draining(_) => {
                self.shutdown();
                Some(PhaseTimeout::Teardown)
            }
            Self::Failed(_) => {
                *self = Self::Cold;
                Some(PhaseTimeout::Retry)
            }
            Self::Cold | Self::Warm | Self::Closing => None,
        }
    }

    pub fn shutdown(&mut self) {
        *self = Self::Closing;
    }

    pub fn deadline(self) -> Option<Instant> {
        match self {
            Self::Warming(at) | Self::Draining(at) | Self::Failed(at) => Some(at),
            Self::Cold | Self::Warm | Self::Closing => None,
        }
    }

    pub fn view(self) -> WebEngineState {
        match self {
            Self::Cold => WebEngineState::Cold,
            Self::Warming(_) => WebEngineState::Warming,
            Self::Warm => WebEngineState::Warm,
            Self::Draining(_) | Self::Closing => WebEngineState::Draining,
            Self::Failed(_) => WebEngineState::Failed,
        }
    }
}
