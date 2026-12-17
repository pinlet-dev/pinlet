//! Capture subscriptions, per-monitor worker ownership, and device replacement.

mod worker;

use std::{
    collections::{hash_map::Entry, HashMap},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, MutexGuard, Weak,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use pinlet_core::geometry::{MonitorId, PhysPoint, ScreenRect};
use pinlet_platform::{
    CaptureError, CaptureSource, CaptureStream, EventSink, StreamId, StreamRequest,
};
use windows::{core::Error, Win32::Foundation::WPARAM};

use crate::{
    gfx::{FrameTexture, GfxDevice},
    monitors::enumerate_monitors,
    runtime::waker::WindowWaker,
};

use super::notify::{self, FrameSchedule, WM_APP_REBUILD_GFX};
use worker::Health;
pub(super) use worker::{access_lost, device_lost, CopyJob, Worker, WorkerConfig};

const IDLE_GRACE: Duration = Duration::from_secs(2);

pub(crate) struct CaptureHub {
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    window: Option<Arc<WindowWaker>>,
    #[cfg(test)]
    dxgi_copies: std::sync::atomic::AtomicUsize,
}

#[derive(Default)]
struct State {
    duplicators: HashMap<MonitorId, DuplicatorHandle>,
    next_number: u64,
    shutdown: bool,
    menu_open: bool,
    rebuild: Option<RebuildRequest>,
}

struct RebuildRequest {
    device: Arc<GfxDevice>,
    posted: bool,
    retry_at: Instant,
}

struct DuplicatorHandle {
    config: WorkerConfig,
    thread: JoinHandle<()>,
    stop: Arc<AtomicBool>,
    subscribers: HashMap<StreamId, Subscriber>,
    idle_until: Option<Instant>,
    revision: u64,
}

struct Subscriber {
    id: StreamId,
    source_rect: ScreenRect,
    monitor_origin: PhysPoint,
    texture: Arc<FrameTexture>,
    max_fps: u8,
    paused: bool,
    frame_pending: Arc<AtomicBool>,
    has_frame: bool,
    schedule: FrameSchedule,
    copy_gate: Arc<CopyGate>,
    sink: Arc<dyn EventSink>,
    health: Health,
}

/// An in-flight job must hold this while issuing a GPU upload. Removing a
/// stream closes its gate before the UI can keep its texture as a snapshot.
struct CopyGate(Mutex<Option<bool>>);

impl CopyGate {
    fn new(automatic: bool) -> Self {
        Self(Mutex::new(Some(automatic)))
    }

    fn lock(&self) -> MutexGuard<'_, Option<bool>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
}

impl Subscriber {
    fn automatic_fps(&self) -> u8 {
        if self.paused {
            0
        } else {
            self.max_fps
        }
    }

    fn desktop_rect(&self) -> ScreenRect {
        self.source_rect
            .translate(self.monitor_origin.x, self.monitor_origin.y)
    }

    fn replace_texture(&mut self, texture: Arc<FrameTexture>) {
        self.reset_capture();
        self.texture = texture;
        self.has_frame = false;
    }

    fn reset_capture(&mut self) {
        *self.copy_gate.lock() = None;
        self.copy_gate = Arc::new(CopyGate::new(self.automatic_fps() != 0));
        self.schedule.reset_texture();
        notify::take_pending(&self.frame_pending);
    }
}

#[derive(Clone, Copy)]
struct StreamRegion {
    monitor: MonitorId,
    bounds: ScreenRect,
    desktop_rect: ScreenRect,
    local_rect: ScreenRect,
}

impl StreamRegion {
    fn resolve(source: CaptureSource) -> Result<Self, CaptureError> {
        let CaptureSource::ScreenRegion { monitor, rect } = source else {
            return Err(CaptureError::Unsupported(
                "Window capture requires WGC".into(),
            ));
        };
        let desktop = enumerate_monitors()?;
        let bounds = desktop
            .get(monitor)
            .ok_or(CaptureError::InvalidRegion)?
            .bounds;
        if rect.is_empty() || !bounds.contains_rect(&rect) {
            return Err(CaptureError::InvalidRegion);
        }
        let local_rect = rect.to_local(bounds.origin());
        if local_rect.translate(bounds.x, bounds.y) != rect {
            return Err(CaptureError::InvalidRegion);
        }
        Ok(Self {
            monitor,
            bounds,
            desktop_rect: rect,
            local_rect,
        })
    }
}

impl CaptureHub {
    pub(crate) fn new(window: Option<Arc<WindowWaker>>) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State::default()),
                changed: Condvar::new(),
                window,
                #[cfg(test)]
                dxgi_copies: Default::default(),
            }),
        }
    }

    pub(super) fn subscribe(
        self: &Arc<Self>,
        req: StreamRequest,
        sink: Arc<dyn EventSink>,
        force_gdi: bool,
    ) -> Result<Box<dyn CaptureStream>, CaptureError> {
        let region = StreamRegion::resolve(req.source)?;
        usize::try_from(req.id.0)
            .map_err(|_| CaptureError::Platform("Stream ID exceeds WPARAM".into()))?;
        let mut state = self.shared.lock();
        if state.shutdown {
            return Err(stopped());
        }
        if state
            .duplicators
            .values()
            .any(|handle| handle.subscribers.contains_key(&req.id))
        {
            return Err(CaptureError::Platform(format!(
                "Capture stream {} is already active",
                req.id.0
            )));
        }

        let (device, texture) = self.allocate(&mut state, region)?;
        let handle = self.worker_for(&mut state, region, device, force_gdi)?;
        handle.insert(Subscriber {
            id: req.id,
            source_rect: region.local_rect,
            monitor_origin: region.bounds.origin(),
            texture,
            max_fps: req.max_fps.min(60),
            paused: false,
            frame_pending: Arc::default(),
            has_frame: false,
            schedule: FrameSchedule::default(),
            copy_gate: Arc::new(CopyGate::new(req.max_fps != 0)),
            sink,
            health: Health::Starting,
        });
        self.shared.changed.notify_all();
        Ok(Box::new(LiveStream {
            hub: Arc::downgrade(self),
            id: req.id,
            monitor: region.monitor,
            force_gdi,
        }))
    }

    /// Takes the latest published crop on the UI thread and rearms its frame wakeup.
    pub(crate) fn take_frame(&self, id: StreamId) -> Option<Arc<FrameTexture>> {
        let state = self.shared.lock();
        let sub = state
            .duplicators
            .values()
            .find_map(|handle| handle.subscribers.get(&id))?;
        (notify::take_pending(&sub.frame_pending) && sub.has_frame)
            .then(|| Arc::clone(&sub.texture))
    }

    /// Reopens duplication interfaces in the existing worker threads.
    pub(crate) fn restart_outputs(&self) {
        self.shared.lock().invalidate_outputs();
        self.shared.changed.notify_all();
    }

    pub(crate) fn set_widget_menu_open(&self, open: bool) {
        let mut state = self.shared.lock();
        state.menu_open = open;
        if open {
            state.invalidate_outputs();
        }
        self.shared.changed.notify_all();
    }

    #[cfg(test)]
    pub(crate) fn dxgi_copies(&self) -> usize {
        self.shared.dxgi_copies.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn worker_count(&self) -> usize {
        self.shared.lock().duplicators.len()
    }

    #[cfg(test)]
    pub(crate) fn simulate_device_loss(&self, device: &Arc<GfxDevice>) {
        self.shared.request_rebuild(&mut self.shared.lock(), device);
    }

    pub(crate) fn rebuild_lost_device(&self) -> Result<Option<Arc<GfxDevice>>, Error> {
        let mut state = self.shared.lock();
        let Some(request) = &mut state.rebuild else {
            return Ok(None);
        };
        request.posted = false;
        request.retry_at = Instant::now() + Duration::from_secs(2);
        let lost = Arc::clone(&request.device);
        let device = GfxDevice::rebuild(&lost)?;
        // Prepare every replacement before publishing the new device generation.
        let mut replacements = Vec::new();
        for (&monitor, handle) in &state.duplicators {
            if Arc::ptr_eq(&handle.config.device, &lost) {
                for sub in handle.subscribers.values() {
                    let texture = FrameTexture::new(Arc::clone(&device), sub.texture.size())?;
                    replacements.push((monitor, sub.id, Arc::new(texture)));
                }
            }
        }
        for (monitor, id, texture) in replacements {
            if let Some(sub) = state
                .duplicators
                .get_mut(&monitor)
                .and_then(|h| h.subscribers.get_mut(&id))
            {
                sub.replace_texture(texture);
            }
        }
        for handle in state.duplicators.values_mut() {
            if Arc::ptr_eq(&handle.config.device, &lost) {
                handle.config.device = Arc::clone(&device);
                handle.changed();
            }
        }
        state.rebuild = None;
        self.shared.changed.notify_all();
        Ok(Some(device))
    }

    /// Called on UI wakes so inactive streams and snapshot-only windows can
    /// recover too. A failed rebuild supplies the loop with a timed retry.
    pub(crate) fn poll_device_loss(&self) -> Option<Instant> {
        let removed = GfxDevice::removed_active();
        let mut state = self.shared.lock();
        if let Some(device) = removed {
            self.shared.request_rebuild(&mut state, &device);
        }
        let request = state.rebuild.as_mut()?;
        self.shared.post_rebuild(request);
        (!request.posted).then_some(request.retry_at)
    }

    pub(crate) fn shutdown(&self) {
        let handles = {
            let mut state = self.shared.lock();
            state.shutdown = true;
            state.rebuild = None;
            for handle in state.duplicators.values() {
                handle.stop.store(true, Ordering::Release);
            }
            std::mem::take(&mut state.duplicators)
        };
        self.shared.changed.notify_all();
        let deadline = Instant::now() + IDLE_GRACE;
        for (_, handle) in handles {
            while !handle.thread.is_finished() && Instant::now() < deadline {
                thread::sleep(
                    deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(10)),
                );
            }
            if handle.thread.is_finished() {
                if handle.thread.join().is_err() {
                    eprintln!("Pinlet capture worker panicked during shutdown");
                }
            } else {
                eprintln!("Pinlet capture worker exceeded the shutdown deadline");
            }
        }
    }

    fn allocate(
        &self,
        state: &mut State,
        region: StreamRegion,
    ) -> Result<(Arc<GfxDevice>, Arc<FrameTexture>), CaptureError> {
        let device = match state.duplicators.values().next() {
            Some(handle) => Arc::clone(&handle.config.device),
            None => GfxDevice::acquire().map_err(worker::capture_error)?,
        };
        let texture =
            FrameTexture::new(Arc::clone(&device), region.local_rect.size()).map_err(|error| {
                if worker::device_lost(&device, &error) {
                    self.shared.request_rebuild(state, &device);
                    CaptureError::DeviceRemoved
                } else {
                    worker::capture_error(error)
                }
            })?;
        Ok((device, Arc::new(texture)))
    }

    fn worker_for<'a>(
        &self,
        state: &'a mut State,
        region: StreamRegion,
        device: Arc<GfxDevice>,
        force_gdi: bool,
    ) -> Result<&'a mut DuplicatorHandle, CaptureError> {
        let handle = match state.duplicators.entry(region.monitor) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                state.next_number += 1;
                let stop = Arc::new(AtomicBool::new(false));
                let worker =
                    Worker::new(Arc::clone(&self.shared), region.monitor, Arc::clone(&stop));
                let name = if force_gdi {
                    "pinlet-gdi".to_owned()
                } else {
                    format!("pinlet-dup-{}", state.next_number)
                };
                let thread = thread::Builder::new()
                    .name(name)
                    .spawn(move || worker.run())
                    .map_err(|error| {
                        CaptureError::Platform(format!("Starting capture worker: {error}"))
                    })?;
                entry.insert(DuplicatorHandle {
                    config: WorkerConfig {
                        bounds: region.bounds,
                        device,
                        force_gdi,
                        generation: 0,
                    },
                    thread,
                    stop,
                    subscribers: HashMap::new(),
                    idle_until: None,
                    revision: 0,
                })
            }
        };
        handle.config.bounds = region.bounds;
        handle.config.force_gdi = force_gdi;
        Ok(handle)
    }

    fn update_source(
        &self,
        stream: &LiveStream,
        source: CaptureSource,
    ) -> Result<MonitorId, CaptureError> {
        let region = StreamRegion::resolve(source)?;
        let mut state = self.shared.lock();
        let previous = state
            .duplicators
            .get(&stream.monitor)
            .and_then(|handle| handle.subscribers.get(&stream.id))
            .ok_or_else(stopped)?;
        if region.monitor == stream.monitor
            && region.desktop_rect == previous.desktop_rect()
            && state.duplicators[&stream.monitor].config.bounds == region.bounds
        {
            return Ok(region.monitor);
        }
        let (device, texture) = self.allocate(&mut state, region)?;
        // Starting the destination may fail. Leave the original subscription live until it succeeds.
        self.worker_for(&mut state, region, device, stream.force_gdi)?;
        let mut sub = state
            .duplicators
            .get_mut(&stream.monitor)
            .and_then(|handle| handle.remove(stream.id))
            .ok_or_else(stopped)?;
        sub.source_rect = region.local_rect;
        sub.monitor_origin = region.bounds.origin();
        sub.replace_texture(texture);
        if let Some(handle) = state.duplicators.get_mut(&region.monitor) {
            handle.insert(sub);
        }
        self.shared.changed.notify_all();
        Ok(region.monitor)
    }
}

impl State {
    fn invalidate_outputs(&mut self) {
        for handle in self.duplicators.values_mut() {
            handle.config.generation = handle.config.generation.wrapping_add(1);
            for sub in handle.subscribers.values_mut() {
                sub.reset_capture();
            }
            handle.changed();
        }
    }
}

impl Drop for CaptureHub {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn request_rebuild(&self, state: &mut State, device: &Arc<GfxDevice>) {
        if state.shutdown {
            return;
        }
        let request = state.rebuild.get_or_insert_with(|| RebuildRequest {
            device: Arc::clone(device),
            posted: false,
            retry_at: Instant::now(),
        });
        self.post_rebuild(request);
    }

    fn post_rebuild(&self, request: &mut RebuildRequest) {
        let now = Instant::now();
        if !request.posted && now >= request.retry_at {
            request.posted = self
                .window
                .as_ref()
                .is_some_and(|window| window.post(WM_APP_REBUILD_GFX, WPARAM(0)));
            if !request.posted {
                request.retry_at = now + Duration::from_millis(100);
            }
        }
    }
}

impl DuplicatorHandle {
    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn insert(&mut self, sub: Subscriber) {
        self.subscribers.insert(sub.id, sub);
        self.idle_until = None;
        self.changed();
    }

    fn remove(&mut self, id: StreamId) -> Option<Subscriber> {
        let sub = self.subscribers.remove(&id)?;
        *sub.copy_gate.lock() = None;
        if self.subscribers.is_empty() {
            self.idle_until = Some(Instant::now() + IDLE_GRACE);
        }
        self.changed();
        Some(sub)
    }
}

struct LiveStream {
    hub: Weak<CaptureHub>,
    id: StreamId,
    monitor: MonitorId,
    force_gdi: bool,
}

impl LiveStream {
    fn change(&self, edit: impl FnOnce(&mut Subscriber)) {
        let Some(hub) = self.hub.upgrade() else {
            return;
        };
        let mut state = hub.shared.lock();
        if let Some(handle) = state.duplicators.get_mut(&self.monitor) {
            if let Some(sub) = handle.subscribers.get_mut(&self.id) {
                let was_automatic = sub.automatic_fps() != 0;
                edit(sub);
                let automatic = sub.automatic_fps() != 0;
                if was_automatic != automatic {
                    *sub.copy_gate.lock() = Some(automatic);
                }
                sub.schedule.mode_changed(was_automatic, automatic);
                handle.changed();
                hub.shared.changed.notify_all();
            }
        }
    }
}

impl CaptureStream for LiveStream {
    fn id(&self) -> StreamId {
        self.id
    }

    fn set_max_fps(&mut self, fps: u8) {
        self.change(|sub| sub.max_fps = fps.min(60));
    }

    fn set_paused(&mut self, paused: bool) {
        self.change(|sub| sub.paused = paused);
    }

    fn request_refresh(&mut self) {
        self.change(|sub| sub.schedule.request_refresh());
    }

    fn update_source(&mut self, source: CaptureSource) -> Result<(), CaptureError> {
        let hub = self.hub.upgrade().ok_or_else(stopped)?;
        self.monitor = hub.update_source(self, source)?;
        Ok(())
    }

    fn stop(self: Box<Self>) {
        drop(self);
    }
}

impl Drop for LiveStream {
    fn drop(&mut self) {
        let Some(hub) = self.hub.upgrade() else {
            return;
        };
        let mut state = hub.shared.lock();
        if let Some(handle) = state.duplicators.get_mut(&self.monitor) {
            handle.remove(self.id);
            hub.shared.changed.notify_all();
        }
    }
}

fn stopped() -> CaptureError {
    CaptureError::Platform("Capture stream has stopped".into())
}
