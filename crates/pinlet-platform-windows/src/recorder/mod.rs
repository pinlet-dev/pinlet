//! Native WGC + Media Foundation screen recorder with floating control bar and red border.

mod border_window;
mod control_bar;
mod mf_writer;
mod worker;

use std::{
    path::PathBuf,
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use pinlet_core::{
    controller::{AppEvent, RecordingTarget},
    geometry::{MonitorInfo, VirtualDesktop},
    recording::{
        next_recording_path, RecordingControlAction, RecordingFps, RecordingMode, RecordingParams,
    },
};
use pinlet_platform::{EventSink, PlatformPaths};

use self::{
    border_window::RecordingBorderWindow,
    control_bar::RecordingControlBar,
    worker::{RecorderWorker, SharedRecordingControl},
};

const BAR_REFRESH: Duration = Duration::from_millis(250);

struct ActiveRecording {
    worker: RecorderWorker,
    control: Arc<SharedRecordingControl>,
    border: Option<RecordingBorderWindow>,
    bar: RecordingControlBar,
    next_refresh: Instant,
}

#[derive(Default)]
pub struct ScreenRecorder {
    active: Option<ActiveRecording>,
}

impl ScreenRecorder {
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn start(
        &mut self,
        target: RecordingTarget,
        fps: RecordingFps,
        save_dir: Option<PathBuf>,
        desktop: &VirtualDesktop,
        paths: &PlatformPaths,
        sink: Arc<dyn EventSink>,
    ) {
        if self.active.is_some() {
            return;
        }
        let Some((mode, monitor)) = resolve_target(target, desktop) else {
            sink.send(AppEvent::RecordingFinished(Err(
                "No display available for screen recording".into(),
            )));
            return;
        };
        let out_dir = save_dir.unwrap_or_else(|| paths.default_recording_dir.clone());
        if let Err(error) = std::fs::create_dir_all(&out_dir) {
            sink.send(AppEvent::RecordingFinished(Err(format!(
                "Could not create recording folder: {error}"
            ))));
            return;
        }
        let unix_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let output_path = next_recording_path(&out_dir, unix_secs);
        let params = match RecordingParams::validate(mode, monitor.bounds, fps, output_path) {
            Ok(params) => params,
            Err(error) => {
                sink.send(AppEvent::RecordingFinished(Err(error.to_string())));
                return;
            }
        };

        let border = if !mode.is_fullscreen() {
            RecordingBorderWindow::open(params.capture_rect, monitor.bounds).ok()
        } else {
            None
        };
        let bar =
            match RecordingControlBar::open(mode, monitor.bounds, monitor.scale, Arc::clone(&sink))
            {
                Ok(bar) => bar,
                Err(error) => {
                    sink.send(AppEvent::RecordingFinished(Err(format!(
                        "Could not open recording toolbar: {error}"
                    ))));
                    return;
                }
            };

        match RecorderWorker::spawn(params, monitor.bounds, Arc::clone(&sink)) {
            Ok((worker, control)) => {
                self.active = Some(ActiveRecording {
                    worker,
                    control,
                    border,
                    bar,
                    next_refresh: Instant::now() + BAR_REFRESH,
                });
            }
            Err(error) => {
                sink.send(AppEvent::RecordingFinished(Err(error)));
            }
        }
    }

    pub fn control(&mut self, action: RecordingControlAction) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        match action {
            RecordingControlAction::TogglePause => {
                let next = !active.control.paused.load(Ordering::Acquire);
                active.control.paused.store(next, Ordering::Release);
                if let Some(border) = &mut active.border {
                    border.set_paused(next);
                }
                let elapsed = active.control.elapsed_ms.load(Ordering::Relaxed);
                active.bar.update(elapsed, next);
            }
            RecordingControlAction::ToggleCollapse => {
                active.bar.toggle_collapse();
            }
            RecordingControlAction::StopAndSave => {
                if let Some(mut active) = self.active.take() {
                    // Close border & control bar immediately while worker finalizes the MP4.
                    drop(active.border);
                    drop(active.bar);
                    active.worker.request_stop(false);
                    active.worker.join();
                }
            }
            RecordingControlAction::CancelDiscard => {
                if let Some(mut active) = self.active.take() {
                    drop(active.border);
                    drop(active.bar);
                    active.worker.request_stop(true);
                    active.worker.join();
                }
            }
        }
    }

    pub fn stop_for_shutdown(&mut self) {
        if let Some(mut active) = self.active.take() {
            drop(active.border);
            drop(active.bar);
            active.worker.request_stop(false);
            active.worker.join();
        }
    }

    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let finished = self
            .active
            .as_ref()
            .is_some_and(|active| active.control.finished.load(Ordering::Acquire));
        if finished {
            if let Some(mut active) = self.active.take() {
                active.worker.join();
            }
            return None;
        }
        let active = self.active.as_mut()?;
        let elapsed = active.control.elapsed_ms.load(Ordering::Relaxed);
        let paused = active.control.paused.load(Ordering::Acquire);
        active.bar.update(elapsed, paused);
        if now >= active.next_refresh {
            active.next_refresh = now + BAR_REFRESH;
        }
        Some(active.next_refresh)
    }
}

fn resolve_target(
    target: RecordingTarget,
    desktop: &VirtualDesktop,
) -> Option<(RecordingMode, MonitorInfo)> {
    match target {
        RecordingTarget::Region { monitor, rect } => {
            let info = desktop
                .monitors
                .iter()
                .find(|m| m.id == monitor)
                .or_else(|| desktop.primary())?
                .clone();
            Some((
                RecordingMode::Region {
                    monitor: info.id,
                    rect,
                },
                info,
            ))
        }
        RecordingTarget::FullScreenMonitor(monitor) => {
            let info = desktop
                .monitors
                .iter()
                .find(|m| m.id == monitor)
                .or_else(|| desktop.primary())?
                .clone();
            Some((
                RecordingMode::FullScreen {
                    monitor: info.id,
                    rect: info.bounds,
                },
                info,
            ))
        }
        RecordingTarget::FullScreenAtCursor => {
            let info = crate::ui_host::window::cursor_monitor()
                .ok()
                .or_else(|| desktop.primary().cloned())?;
            Some((
                RecordingMode::FullScreen {
                    monitor: info.id,
                    rect: info.bounds,
                },
                info,
            ))
        }
    }
}
