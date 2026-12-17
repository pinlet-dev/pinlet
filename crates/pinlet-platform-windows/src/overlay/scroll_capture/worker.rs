//! Background GDI frame grabber and incremental `ScrollStitcher` worker thread.

use std::{
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crossbeam_channel::{unbounded, Receiver, Sender};
use pinlet_core::{
    geometry::ScreenRect,
    image::CpuImage,
    scroll_capture::{ScrollStitcher, StitchStatus},
};
use pinlet_platform::UiWaker;

use crate::{capture::capture_region_gdi, runtime::waker::WindowWaker};

/// Periodic fallback frame capture interval (~120 ms).
const PERIODIC_INTERVAL: Duration = Duration::from_millis(120);
/// Delay after a `WH_MOUSE_LL` wheel event before capturing so smooth scrolling settles (~80 ms).
const WHEEL_DEBOUNCE: Duration = Duration::from_millis(80);

pub(super) struct PreviewUpdate {
    pub thumbnail: Option<CpuImage>,
    pub width: u32,
    pub total_height: u32,
    pub frame_count: u32,
    pub lost_overlap: bool,
    pub max_height_reached: bool,
}

#[derive(Default)]
struct SignalState {
    stop: bool,
    cancel: bool,
    wheel_due: Option<Instant>,
}

struct SharedSignal {
    state: Mutex<SignalState>,
    cv: Condvar,
}

pub(super) struct StitchWorker {
    signal: Arc<SharedSignal>,
    updates: Receiver<PreviewUpdate>,
    result_rx: Receiver<Option<CpuImage>>,
    handle: Option<JoinHandle<()>>,
}

impl StitchWorker {
    pub(super) fn spawn(
        region: ScreenRect,
        preview_max_w: u32,
        preview_max_h: u32,
        waker: Option<Arc<WindowWaker>>,
    ) -> Result<Self, String> {
        let signal = Arc::new(SharedSignal {
            state: Mutex::new(SignalState::default()),
            cv: Condvar::new(),
        });
        let (update_tx, updates) = unbounded();
        let (result_tx, result_rx) = unbounded();
        let worker_signal = Arc::clone(&signal);
        let handle = thread::Builder::new()
            .name("pinlet-scroll-stitch".into())
            .spawn(move || {
                run_worker(
                    region,
                    preview_max_w.max(32),
                    preview_max_h.max(32),
                    worker_signal,
                    update_tx,
                    result_tx,
                    waker,
                );
            })
            .map_err(|error| format!("Could not start scroll stitch worker: {error}"))?;
        Ok(Self {
            signal,
            updates,
            result_rx,
            handle: Some(handle),
        })
    }

    /// Schedules a debounced capture `80ms` after a mouse wheel event.
    pub(super) fn notify_wheel(&self) {
        if let Ok(mut state) = self.signal.state.lock() {
            state.wheel_due = Some(Instant::now() + WHEEL_DEBOUNCE);
            self.signal.cv.notify_one();
        }
    }

    /// Drains pending preview updates and returns only the newest one.
    pub(super) fn take_latest_update(&self) -> Option<PreviewUpdate> {
        let mut latest = None;
        while let Ok(update) = self.updates.try_recv() {
            latest = Some(update);
        }
        latest
    }

    /// Stops the worker and returns the final stitched image without cloning.
    pub(super) fn finish_and_take(mut self) -> Option<CpuImage> {
        if let Ok(mut state) = self.signal.state.lock() {
            state.stop = true;
            self.signal.cv.notify_one();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        self.result_rx.try_recv().ok().flatten()
    }

    /// Cancels the worker and discards the stitched buffer.
    pub(super) fn cancel(mut self) {
        if let Ok(mut state) = self.signal.state.lock() {
            state.stop = true;
            state.cancel = true;
            self.signal.cv.notify_one();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for StitchWorker {
    fn drop(&mut self) {
        if let Ok(mut state) = self.signal.state.lock() {
            state.stop = true;
            state.cancel = true;
            self.signal.cv.notify_one();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn run_worker(
    region: ScreenRect,
    preview_max_w: u32,
    preview_max_h: u32,
    signal: Arc<SharedSignal>,
    update_tx: Sender<PreviewUpdate>,
    result_tx: Sender<Option<CpuImage>>,
    waker: Option<Arc<WindowWaker>>,
) {
    let mut stitcher = ScrollStitcher::default();
    let mut lost_overlap = false;
    let mut max_height_reached = false;

    // Capture the initial frame immediately once the frozen overlay is gone.
    capture_and_step(
        region,
        preview_max_w,
        preview_max_h,
        &mut stitcher,
        &mut lost_overlap,
        &mut max_height_reached,
        &update_tx,
        waker.as_deref(),
    );

    let mut next_periodic = Instant::now() + PERIODIC_INTERVAL;

    loop {
        let cancelled = {
            let mut state = match signal.state.lock() {
                Ok(guard) => guard,
                Err(_) => break,
            };
            loop {
                if state.stop {
                    break state.cancel;
                }
                let now = Instant::now();
                let due = match state.wheel_due {
                    Some(wheel) => wheel.min(next_periodic),
                    None => next_periodic,
                };
                if now >= due {
                    if state.wheel_due.is_some_and(|w| now >= w) {
                        state.wheel_due = None;
                    }
                    break false;
                }
                let wait = due.saturating_duration_since(now);
                state = match signal.cv.wait_timeout(state, wait) {
                    Ok((guard, _)) => guard,
                    Err(_) => return,
                };
            }
        };

        if cancelled {
            return;
        }
        if signal.state.lock().is_ok_and(|state| state.stop) {
            break;
        }

        capture_and_step(
            region,
            preview_max_w,
            preview_max_h,
            &mut stitcher,
            &mut lost_overlap,
            &mut max_height_reached,
            &update_tx,
            waker.as_deref(),
        );
        next_periodic = Instant::now() + PERIODIC_INTERVAL;
    }

    let cancelled = signal.state.lock().is_ok_and(|state| state.cancel);
    if !cancelled {
        let _ = result_tx.send(stitcher.into_image());
    }
}

#[allow(clippy::too_many_arguments)]
fn capture_and_step(
    region: ScreenRect,
    preview_max_w: u32,
    preview_max_h: u32,
    stitcher: &mut ScrollStitcher,
    lost_overlap: &mut bool,
    max_height_reached: &mut bool,
    update_tx: &Sender<PreviewUpdate>,
    waker: Option<&WindowWaker>,
) {
    let Ok(frame) = capture_region_gdi(region) else {
        return;
    };
    let status = stitcher.push_frame(&frame);
    match status {
        StitchStatus::Initialized { .. } | StitchStatus::Appended { .. } => {
            *lost_overlap = false;
            let thumbnail = stitcher.build_preview_thumbnail(preview_max_w, preview_max_h);
            let _ = update_tx.send(PreviewUpdate {
                thumbnail,
                width: stitcher.width(),
                total_height: stitcher.total_height(),
                frame_count: stitcher.frame_count(),
                lost_overlap: false,
                max_height_reached: false,
            });
            if let Some(waker) = waker {
                waker.wake();
            }
        }
        StitchStatus::MaxHeightReached { .. } => {
            *lost_overlap = false;
            let changed = !*max_height_reached;
            *max_height_reached = true;
            if changed {
                let thumbnail = stitcher.build_preview_thumbnail(preview_max_w, preview_max_h);
                let _ = update_tx.send(PreviewUpdate {
                    thumbnail,
                    width: stitcher.width(),
                    total_height: stitcher.total_height(),
                    frame_count: stitcher.frame_count(),
                    lost_overlap: false,
                    max_height_reached: true,
                });
                if let Some(waker) = waker {
                    waker.wake();
                }
            }
        }
        StitchStatus::LostOverlap => {
            if !*lost_overlap {
                *lost_overlap = true;
                let _ = update_tx.send(PreviewUpdate {
                    thumbnail: None,
                    width: stitcher.width(),
                    total_height: stitcher.total_height(),
                    frame_count: stitcher.frame_count(),
                    lost_overlap: true,
                    max_height_reached: *max_height_reached,
                });
                if let Some(waker) = waker {
                    waker.wake();
                }
            }
        }
        StitchStatus::NoChange | StitchStatus::DimensionMismatch => {}
    }
}
