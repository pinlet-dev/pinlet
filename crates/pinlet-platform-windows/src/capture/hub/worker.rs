//! Shared worker scheduling and status delivery for the two capture backends.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use pinlet_core::{
    controller::StreamStatus,
    geometry::{MonitorId, ScreenRect},
    widget::WidgetId,
};
use pinlet_platform::{AppEvent, CaptureError, EventSink, StreamId};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::E_ACCESSDENIED,
        Graphics::Dxgi::{
            DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED,
            DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DRIVER_INTERNAL_ERROR,
            DXGI_ERROR_SESSION_DISCONNECTED,
        },
        System::Com::COINIT_MULTITHREADED,
    },
};

use crate::{
    capture::{
        dxgi_dup, gdi_poll,
        notify::{self, CaptureTicket, GDI_MAX_FPS},
    },
    gfx::{FrameTexture, GfxDevice},
    win_util::raii::ComScope,
};

use super::{DuplicatorHandle, Shared, Subscriber};

#[derive(Clone)]
pub(in crate::capture) struct WorkerConfig {
    pub(in crate::capture) device: Arc<GfxDevice>,
    pub(in crate::capture) bounds: ScreenRect,
    pub(super) force_gdi: bool,
    pub(super) generation: u64,
}

impl WorkerConfig {
    fn matches(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.device, &other.device)
            && self.bounds == other.bounds
            && self.force_gdi == other.force_gdi
            && self.generation == other.generation
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Health {
    Starting,
    Running,
    Recovering,
    Fatal,
}

pub(in crate::capture) struct Worker {
    shared: Arc<Shared>,
    monitor: MonitorId,
    stop: Arc<AtomicBool>,
}

pub(in crate::capture) struct CopyJob {
    id: StreamId,
    pub(in crate::capture) source_rect: ScreenRect,
    pub(in crate::capture) texture: Arc<FrameTexture>,
    ticket: CaptureTicket,
    copy_gate: Arc<super::CopyGate>,
    written: bool,
}

pub(in crate::capture) struct WaitPlan {
    pub(in crate::capture) revision: u64,
    pub(in crate::capture) delay: Option<Duration>,
}

type Delivery = (Arc<dyn EventSink>, AppEvent);

impl Worker {
    pub(super) fn new(shared: Arc<Shared>, monitor: MonitorId, stop: Arc<AtomicBool>) -> Self {
        Self {
            shared,
            monitor,
            stop,
        }
    }

    pub(super) fn run(self) {
        let com = ComScope::initialize(COINIT_MULTITHREADED);
        while let Some(config) = self.next_config() {
            if let Err(error) = &com {
                self.report(&config, Health::Fatal, Some(&error.to_string()));
                if let Some(revision) = self.access(&config, |handle| handle.revision) {
                    self.wait(
                        &config,
                        WaitPlan {
                            revision,
                            delay: None,
                        },
                    );
                }
                continue;
            }
            let result = if config.force_gdi {
                gdi_poll::run(&self, &config)
            } else {
                dxgi_dup::run(&self, &config)
            };
            if let Err(error) = result {
                self.recover_device(&config, &error);
            }
        }
    }

    pub(in crate::capture) fn monitor(&self) -> MonitorId {
        self.monitor
    }

    fn next_config(&self) -> Option<WorkerConfig> {
        let mut state = self.shared.lock();
        loop {
            let handle = state.duplicators.get(&self.monitor)?;
            if self.stop.load(Ordering::Acquire) {
                return None;
            }
            let Some(until) = handle.idle_until else {
                if !state.menu_open {
                    return Some(handle.config.clone());
                }
                state = self
                    .shared
                    .changed
                    .wait(state)
                    .unwrap_or_else(|error| error.into_inner());
                continue;
            };
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                // This thread has already released its duplication. A replacement
                // worker may start as soon as the entry is removed.
                state.duplicators.remove(&self.monitor);
                return None;
            }
            (state, _) = self
                .shared
                .changed
                .wait_timeout(state, remaining)
                .unwrap_or_else(|error| error.into_inner());
        }
    }

    fn access<R>(
        &self,
        config: &WorkerConfig,
        use_handle: impl FnOnce(&mut DuplicatorHandle) -> R,
    ) -> Option<R> {
        let mut state = self.shared.lock();
        let handle = state.duplicators.get_mut(&self.monitor)?;
        self.is_current(handle, config).then(|| use_handle(handle))
    }

    fn is_current(&self, handle: &DuplicatorHandle, config: &WorkerConfig) -> bool {
        !self.stop.load(Ordering::Acquire)
            && handle.config.matches(config)
            && handle.idle_until.is_none_or(|until| Instant::now() < until)
    }

    pub(in crate::capture) fn wait(&self, config: &WorkerConfig, plan: WaitPlan) {
        let state = self.shared.lock();
        let Some(handle) = state.duplicators.get(&self.monitor) else {
            return;
        };
        if !self.is_current(handle, config) || handle.revision != plan.revision {
            return;
        }
        let idle = handle
            .idle_until
            .map(|until| until.saturating_duration_since(Instant::now()));
        if let Some(delay) = earliest(plan.delay, idle) {
            drop(self.shared.changed.wait_timeout(state, delay));
        } else {
            drop(self.shared.changed.wait(state));
        }
    }

    pub(in crate::capture) fn wait_for_subscribers(&self, config: &WorkerConfig) -> bool {
        while let Some((active, revision)) = self.access(config, |handle| {
            (!handle.subscribers.is_empty(), handle.revision)
        }) {
            if active {
                return true;
            }
            self.wait(
                config,
                WaitPlan {
                    revision,
                    delay: None,
                },
            );
        }
        false
    }

    pub(in crate::capture) fn wait_until(&self, config: &WorkerConfig, deadline: Instant) {
        while let Some(revision) = self.access(config, |handle| handle.revision) {
            let delay = deadline.saturating_duration_since(Instant::now());
            if delay.is_zero() {
                break;
            }
            self.wait(
                config,
                WaitPlan {
                    revision,
                    delay: Some(delay),
                },
            );
        }
    }

    pub(in crate::capture) fn dxgi_wait(&self, config: &WorkerConfig) -> Option<(bool, WaitPlan)> {
        self.access(config, |handle| {
            let mut delay = None;
            let mut capture = false;
            for sub in handle.subscribers.values_mut() {
                delay = earliest(delay, self.flush_notice(sub, sub.max_fps));
                let fps = sub.automatic_fps();
                capture |= config.bounds.contains_rect(&sub.desktop_rect())
                    && sub.schedule.wants_capture(fps != 0);
            }
            (
                capture,
                WaitPlan {
                    revision: handle.revision,
                    delay,
                },
            )
        })
    }

    pub(in crate::capture) fn dxgi_jobs(
        &self,
        config: &WorkerConfig,
        jobs: &mut Vec<CopyJob>,
        intersects_changes: impl Fn(ScreenRect) -> bool,
    ) {
        jobs.clear();
        self.access(config, |handle| {
            for sub in handle.subscribers.values() {
                let rect = sub.desktop_rect();
                if !config.bounds.contains_rect(&rect) {
                    continue;
                }
                let local = rect.to_local(config.bounds.origin());
                if let Some(ticket) = sub
                    .schedule
                    .dxgi_copy(sub.automatic_fps() != 0, || intersects_changes(local))
                {
                    jobs.push(CopyJob::new(sub, local, ticket));
                }
            }
        });
    }

    pub(in crate::capture) fn poll_jobs(
        &self,
        config: &WorkerConfig,
        jobs: &mut Vec<CopyJob>,
        force_only: bool,
    ) -> Option<WaitPlan> {
        jobs.clear();
        self.access(config, |handle| {
            let mut delay = None;
            for sub in handle.subscribers.values_mut() {
                if !force_only {
                    delay = earliest(delay, self.flush_notice(sub, sub.max_fps.min(GDI_MAX_FPS)));
                }
                let rect = sub.desktop_rect();
                if !config.bounds.contains_rect(&rect) {
                    continue;
                }
                let Some(poll_in) = sub.schedule.poll_in(sub.automatic_fps(), force_only) else {
                    continue;
                };
                if poll_in.is_zero() {
                    let ticket = sub.schedule.begin_poll();
                    jobs.push(CopyJob::new(sub, rect, ticket));
                } else {
                    delay = earliest(delay, Some(poll_in));
                }
            }
            WaitPlan {
                revision: handle.revision,
                delay,
            }
        })
    }

    pub(in crate::capture) fn copied(&self, config: &WorkerConfig, jobs: &[CopyJob]) {
        let mut deliveries = Vec::new();
        self.access(config, |handle| {
            for job in jobs.iter().filter(|job| job.written) {
                if let Some(sub) = job.current(handle) {
                    let automatic = sub.automatic_fps() != 0;
                    sub.has_frame |= sub.schedule.copied(job.ticket, automatic);
                    deliveries.extend(set_health(sub, Health::Running, None));
                }
            }
        });
        deliver(deliveries);
    }

    #[cfg(test)]
    pub(in crate::capture) fn count_dxgi_copies(&self, jobs: &[CopyJob]) {
        let written = jobs.iter().filter(|job| job.written).count();
        self.shared
            .dxgi_copies
            .fetch_add(written, Ordering::Relaxed);
    }

    pub(in crate::capture) fn recovered(&self, config: &WorkerConfig) {
        self.report(config, Health::Running, None);
    }

    pub(in crate::capture) fn recovering(&self, config: &WorkerConfig, error: &Error) {
        self.report(config, Health::Recovering, Some(&error.to_string()));
    }

    pub(in crate::capture) fn poll_error(
        &self,
        config: &WorkerConfig,
        job: &CopyJob,
        error: &Error,
    ) {
        let delivery = self
            .access(config, |handle| {
                set_health(
                    job.current(handle)?,
                    Health::Recovering,
                    Some(&error.to_string()),
                )
            })
            .flatten();
        deliver(delivery);
    }

    fn flush_notice(&self, sub: &mut Subscriber, fps: u8) -> Option<Duration> {
        let delay = sub.schedule.notice_in(fps)?;
        if delay.is_zero() {
            let posted =
                notify::post_frame(self.shared.window.as_deref(), sub.id, &sub.frame_pending);
            sub.schedule.notified(posted);
            return sub.schedule.notice_in(fps);
        }
        Some(delay)
    }

    fn report(&self, config: &WorkerConfig, health: Health, reason: Option<&str>) {
        let mut deliveries = Vec::new();
        self.access(config, |handle| {
            for sub in handle.subscribers.values_mut() {
                let update = if config.bounds.contains_rect(&sub.desktop_rect()) {
                    set_health(sub, health, reason)
                } else {
                    set_health(
                        sub,
                        Health::Recovering,
                        Some("The region is outside the current display bounds"),
                    )
                };
                deliveries.extend(update);
            }
        });
        deliver(deliveries);
    }

    fn recover_device(&self, config: &WorkerConfig, error: &Error) {
        while self.wait_for_subscribers(config) {
            self.recovering(config, error);
            {
                let mut state = self.shared.lock();
                if !state
                    .duplicators
                    .get(&self.monitor)
                    .is_some_and(|handle| self.is_current(handle, config))
                {
                    return;
                }
                self.shared.request_rebuild(&mut state, &config.device);
            }
            self.wait_until(config, Instant::now() + Duration::from_secs(2));
        }
    }
}

impl CopyJob {
    fn new(sub: &Subscriber, source_rect: ScreenRect, ticket: CaptureTicket) -> Self {
        Self {
            id: sub.id,
            source_rect,
            texture: Arc::clone(&sub.texture),
            ticket,
            copy_gate: Arc::clone(&sub.copy_gate),
            written: false,
        }
    }

    pub(in crate::capture) fn write(
        &mut self,
        copy: impl FnOnce(&FrameTexture) -> Result<()>,
    ) -> Result<()> {
        let permission = self.copy_gate.lock();
        if permission.is_some_and(|automatic| automatic || self.ticket.is_refresh()) {
            copy(&self.texture)?;
            self.written = true;
        }
        Ok(())
    }

    fn current<'a>(&self, handle: &'a mut DuplicatorHandle) -> Option<&'a mut Subscriber> {
        handle
            .subscribers
            .get_mut(&self.id)
            .filter(|sub| Arc::ptr_eq(&self.texture, &sub.texture))
    }
}

fn earliest(a: Option<Duration>, b: Option<Duration>) -> Option<Duration> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        _ => a.or(b),
    }
}

fn set_health(sub: &mut Subscriber, to: Health, reason: Option<&str>) -> Option<Delivery> {
    let from = sub.health;
    if from == to {
        return None;
    }
    sub.health = to;
    let status = match to {
        Health::Starting => return None,
        Health::Running if from == Health::Starting => StreamStatus::Started,
        Health::Running => StreamStatus::Recovered,
        Health::Recovering | Health::Fatal => {
            sub.schedule.reset_texture();
            let reason = reason.unwrap_or("Capture worker failed").to_owned();
            if to == Health::Recovering {
                StreamStatus::Recovering { reason }
            } else {
                StreamStatus::Fatal { reason }
            }
        }
    };
    Some((
        Arc::clone(&sub.sink),
        AppEvent::Stream {
            id: WidgetId(sub.id.0),
            status,
        },
    ))
}

fn deliver(events: impl IntoIterator<Item = Delivery>) {
    for (sink, event) in events {
        sink.send(event);
    }
}

pub(in crate::capture) fn access_lost(error: &Error) -> bool {
    matches!(
        error.code(),
        E_ACCESSDENIED | DXGI_ERROR_ACCESS_LOST | DXGI_ERROR_SESSION_DISCONNECTED
    )
}

pub(in crate::capture) fn device_lost(device: &GfxDevice, error: &Error) -> bool {
    removed_hresult(error) || device.is_removed()
}

fn removed_hresult(error: &Error) -> bool {
    matches!(
        error.code(),
        DXGI_ERROR_DEVICE_REMOVED
            | DXGI_ERROR_DEVICE_RESET
            | DXGI_ERROR_DEVICE_HUNG
            | DXGI_ERROR_DRIVER_INTERNAL_ERROR
    )
}

pub(super) fn capture_error(error: Error) -> CaptureError {
    if removed_hresult(&error) {
        CaptureError::DeviceRemoved
    } else if access_lost(&error) {
        CaptureError::AccessLost(error.to_string())
    } else {
        CaptureError::Platform(error.to_string())
    }
}
