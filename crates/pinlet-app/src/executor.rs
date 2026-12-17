mod screen_annotate;
mod streams;

use std::{ops::ControlFlow, sync::Arc, time::Instant};

use pinlet_core::{
    config::{AppConfig, HotkeyConfig},
    controller::{
        AppCommand, AppEvent, ExportOutcome, ExportRequest, ExportSource, ExportTarget,
        ScreenAnnotateOutcome, ScrollCaptureOutcome, SelectionOutcome, SelectionPurpose,
        SelectionRequest, ToastKind, WebCommand,
    },
    geometry::VirtualDesktop,
    hotkey::HotkeySpec,
    widget::{WidgetId, WidgetState, WindowToken},
};
use pinlet_platform::{overlay::WidgetWindowSpec, EventSink, Platform, UiWaker};
use pinlet_platform_windows::{
    capture::window_catalog,
    gfx::GfxDevice,
    overlay::{SelectionCrop, WindowsOverlay},
    recorder::ScreenRecorder,
    runtime::memtrim,
    system::{capture_affinity, locale, window_cloak::WindowCloakManager},
};

use crate::{
    export_worker::Publish,
    logging::LogGuard,
    persist::{Persistence, StartupWidgets},
    web_executor::WebExecutor,
};
use streams::Streams;

pub(crate) struct Executor<'a> {
    persistence: Persistence,
    registered_hotkeys: [Option<HotkeySpec>; 3],
    autostart: bool,
    startup_notice: Option<String>,
    sink: Arc<dyn EventSink>,
    overlay: WindowsOverlay,
    streams: Streams,
    recorder: ScreenRecorder,
    cloaks: WindowCloakManager,
    io: &'a LogGuard,
    selection_failure: Option<String>,
    screen_annotate_failure: Option<String>,
    scroll_capture_failure: Option<String>,
    widget_creation_failures: Vec<(WidgetId, String)>,
    pub(crate) web: WebExecutor,
}

impl<'a> Executor<'a> {
    pub(crate) fn new(
        persistence: Persistence,
        autostart: bool,
        startup_notice: Option<String>,
        sink: Arc<dyn EventSink>,
        overlay: WindowsOverlay,
        waker: Arc<dyn UiWaker>,
        io: &'a LogGuard,
    ) -> Self {
        Self {
            persistence,
            registered_hotkeys: [None; 3],
            autostart,
            startup_notice,
            sink,
            overlay,
            streams: Streams::new(waker),
            recorder: ScreenRecorder::default(),
            cloaks: WindowCloakManager::default(),
            io,
            selection_failure: None,
            screen_annotate_failure: None,
            scroll_capture_failure: None,
            widget_creation_failures: Vec::new(),
            web: WebExecutor::default(),
        }
    }

    pub(crate) fn run(
        &mut self,
        commands: Vec<AppCommand>,
        config: &AppConfig,
        platform: &mut Platform,
        crop: Option<SelectionCrop>,
    ) -> ControlFlow<i32, Option<Instant>> {
        if locale::set_preference(config.general.language) {
            self.overlay.refresh_language();
            platform.web.refresh_language();
            platform.web_picker.refresh_language();
        }
        for command in commands {
            match command {
                AppCommand::RegisterHotkeys(config) => self.register_hotkeys(config, platform),
                AppCommand::UpdateTray(model) => match platform.tray.install(&model) {
                    Ok(()) => {
                        if let Some(notice) = self.startup_notice.take() {
                            platform.tray.toast(ToastKind::Warn, &notice);
                        }
                    }
                    Err(error) => tracing::warn!(%error, "Could not update the tray"),
                },
                AppCommand::SetAutostart(enabled) => self.set_autostart(enabled, config, platform),
                AppCommand::PersistConfig(config) => {
                    platform.web.configure(&config.web);
                    self.persistence.schedule_config(config);
                }
                AppCommand::PersistConfigNow(config) => {
                    platform.web.configure(&config.web);
                    self.persistence.save_config_now(&self.io.0, config);
                }
                AppCommand::UpdateCaptureAffinity {
                    exclude_from_capture,
                } => {
                    if let Err(error) = capture_affinity::set_excluded(exclude_from_capture) {
                        tracing::warn!(%error, "Could not apply capture visibility to every window");
                    }
                }
                AppCommand::PersistWidgets(widgets) => {
                    self.web.saved_widgets(&widgets, platform);
                    self.persistence.schedule_widgets(widgets);
                }
                AppCommand::Toast(kind, message) => platform.tray.toast(kind, &message),
                AppCommand::ShowNotificationCard(card) => {
                    platform.ui.show_notification_card(card);
                }
                AppCommand::BeginSelection(request) => {
                    if let Err(error) = Self::begin_selection(request, platform) {
                        Self::close_selection(platform);
                        self.selection_failure = Some(error);
                    }
                }
                AppCommand::CancelSelection => Self::close_selection(platform),
                AppCommand::BeginScreenAnnotate { .. } => {
                    if let Err(error) = self.begin_screen_annotate(config, platform) {
                        self.close_screen_annotate(platform);
                        self.screen_annotate_failure = Some(error);
                    }
                }
                AppCommand::CancelScreenAnnotate => self.close_screen_annotate(platform),
                AppCommand::BeginScrollCapture {
                    monitor,
                    rect,
                    accent,
                } => {
                    if let Err(error) = self.begin_scroll_capture(monitor, rect, accent, platform) {
                        self.close_scroll_capture(platform);
                        self.scroll_capture_failure = Some(error);
                    }
                }
                AppCommand::CancelScrollCapture => self.close_scroll_capture(platform),
                AppCommand::CreateSnapshotWidget { state, image } => {
                    let id = state.id;
                    if let Err(error) =
                        self.create_snapshot_widget(*state, *image, config, platform)
                    {
                        tracing::warn!(%id, %error, "Could not create annotated snapshot widget");
                        self.widget_creation_failures.push((id, error));
                    }
                }
                AppCommand::CreateWidget {
                    state,
                    initial_frame_from_selection,
                } => {
                    let id = state.id;
                    if let Err(error) = self.create_widget(
                        state,
                        initial_frame_from_selection,
                        config,
                        crop.as_ref(),
                        platform,
                    ) {
                        tracing::warn!(%id, %error, "Could not create the widget");
                        self.widget_creation_failures.push((id, error));
                        if initial_frame_from_selection {
                            // The following commands describe an optimistic pin. The reducer
                            // supplies corrected commands after rolling it back.
                            return ControlFlow::Continue(None);
                        }
                    }
                }
                AppCommand::ApplyWidgetPatch { id, patch } => {
                    if self.web.routed(id) {
                        self.web.patch(id, patch, platform);
                        continue;
                    }
                    let freeze = patch.mode_snapshot_freeze;
                    platform.overlay.apply_patch(id, patch);
                    if freeze {
                        match platform.overlay.read_widget_image(id) {
                            Ok(image) => self.persistence.cache_snapshot(
                                &self.io.0,
                                id,
                                Arc::new(image),
                                Publish::Replace,
                            ),
                            Err(error) => {
                                tracing::warn!(%id, %error, "Could not cache the frozen frame")
                            }
                        }
                    }
                }
                AppCommand::DestroyWidget(id) => {
                    if !self.web.destroy(id, platform) {
                        platform.overlay.destroy_widget(id);
                    }
                }
                AppCommand::StartStream { id, request } => {
                    if self
                        .widget_creation_failures
                        .iter()
                        .any(|(failed, _)| *failed == id)
                    {
                        continue;
                    }
                    self.overlay.set_live(id);
                    self.streams.start(id, request, platform.capturer.as_ref());
                }
                AppCommand::UpdateStream {
                    id,
                    max_fps,
                    paused,
                } => {
                    self.streams.update(id, max_fps, paused);
                }
                AppCommand::StopStream(id) => self.streams.stop(id),
                AppCommand::RefreshWidgetNow(id) => self.streams.refresh(id),
                AppCommand::Export(request) => self.export(request, crop.as_ref(), platform),
                AppCommand::OpenSettings { config, widgets } => {
                    platform.ui.open_settings(*config, widgets);
                }
                AppCommand::CloseSettings => {
                    tracing::debug!("Settings closed");
                    platform.ui.close_settings();
                }
                AppCommand::UpdateSettingsWidgets(widgets) => {
                    platform.ui.update_settings_widgets(widgets)
                }
                AppCommand::Quit => {
                    self.cloaks.shutdown();
                    self.recorder.stop_for_shutdown();
                    self.streams.stop_all();
                    self.flush(platform);
                    platform.tray.remove();
                    platform.hotkeys.unregister_all();
                    self.web.shutdown(platform);
                    return self.finish_shutdown(platform);
                }
                AppCommand::StartRecording { target, fps, dir } => {
                    self.recorder.start(
                        target,
                        fps,
                        dir,
                        &platform.desktop,
                        &platform.paths,
                        Arc::clone(&self.sink),
                    );
                }
                AppCommand::ControlRecording(action) => self.recorder.control(action),
                AppCommand::StopRecording => self.recorder.stop_for_shutdown(),
                AppCommand::SetWindowCloak { window, cloaked } => {
                    if let Err(error) = self.cloaks.set_cloaked(window, cloaked) {
                        tracing::warn!(%error, cloaked, "Could not update monitored window cloak");
                    }
                }
                AppCommand::InterceptMinimizeToCloak { window } => {
                    if let Err(error) = self.cloaks.intercept_minimize_to_cloak(window) {
                        tracing::warn!(%error, "Could not convert minimized window into cloak");
                    }
                }
                AppCommand::Web(WebCommand::ToggleInteractiveAtCursor) => {
                    self.web.run(
                        WebCommand::ToggleInteractiveAtCursor,
                        config,
                        platform,
                        self.sink.as_ref(),
                    );
                }
                AppCommand::Web(command) => {
                    self.web.run(command, config, platform, self.sink.as_ref())
                }
                AppCommand::PlayTrayReady => {
                    tracing::info!(command = ?AppCommand::PlayTrayReady, "Command deferred to a later milestone")
                }
            }
        }
        ControlFlow::Continue(None)
    }

    /// Delivers startup failure to the reducer before handling the next UI event.
    pub(crate) fn take_selection_failure(&mut self) -> Option<SelectionOutcome> {
        self.selection_failure.take().map(SelectionOutcome::Failed)
    }

    pub(crate) fn take_screen_annotate_failure(&mut self) -> Option<ScreenAnnotateOutcome> {
        self.screen_annotate_failure
            .take()
            .map(ScreenAnnotateOutcome::Failed)
    }

    pub(crate) fn take_scroll_capture_failure(&mut self) -> Option<ScrollCaptureOutcome> {
        self.scroll_capture_failure
            .take()
            .map(ScrollCaptureOutcome::Failed)
    }

    pub(crate) fn take_widget_creation_failures(&mut self) -> Vec<(WidgetId, String)> {
        std::mem::take(&mut self.widget_creation_failures)
    }

    pub(crate) fn prepare_startup(
        &mut self,
        mut startup: StartupWidgets,
        desktop: &VirtualDesktop,
    ) -> Vec<WidgetState> {
        if let Some(notice) = startup.notice.take() {
            let notice = notice.message(locale::strings());
            self.startup_notice = Some(match self.startup_notice.take() {
                Some(previous) => format!("{previous}\n{notice}"),
                None => notice,
            });
        }
        self.persistence.prepare_startup(startup, desktop)
    }

    pub(crate) fn defer_window_capture(&mut self) {
        self.streams.defer_window_capture();
    }

    pub(crate) fn complete_window_capture_probe(&mut self, platform: &Platform) {
        self.streams
            .complete_window_capture_probe(platform.capturer.as_ref());
    }

    pub(crate) fn next_stream_event(&self) -> Option<AppEvent> {
        self.streams.next_status()
    }

    pub(crate) fn restore_graphics(
        &mut self,
        widgets: impl IntoIterator<Item = WidgetId>,
        platform: &Platform,
    ) {
        self.persistence.restore_cached_frames(&self.io.0, widgets);
        self.streams.retry_after_rebuild(platform.capturer.as_ref());
    }

    fn begin_selection(
        mut request: SelectionRequest,
        platform: &mut Platform,
    ) -> Result<(), String> {
        let start = Instant::now();
        request.desktop = platform
            .capturer
            .enumerate_monitors()
            .map_err(|error| error.to_string())?;
        request.windows = window_catalog::snapshot().map_err(|error| error.to_string())?;
        let catalog_ready = Instant::now();
        // Keep the device alive across the desktop readback and overlay upload.
        let _device = GfxDevice::acquire()
            .map_err(|error| format!("Could not start selection graphics: {error}"))?;
        let device_ready = Instant::now();
        if request.purpose == SelectionPurpose::Capture {
            request.frozen = platform
                .capturer
                .capture_all_monitors_once()
                .map_err(|error| error.to_string())?;
        }
        let captured = Instant::now();
        platform
            .hotkeys
            .register_temporary_escape()
            .map_err(|error| format!("Could not register selection Escape: {error}"))?;
        platform
            .overlay
            .begin_selection(request)
            .map_err(|error| error.to_string())?;
        tracing::info!(
            elapsed_ms = start.elapsed().as_millis() as u64,
            catalog_ms = catalog_ready.duration_since(start).as_millis() as u64,
            device_ms = device_ready.duration_since(catalog_ready).as_millis() as u64,
            capture_ms = captured.duration_since(device_ready).as_millis() as u64,
            overlay_ms = captured.elapsed().as_millis() as u64,
            "Selection overlay shown"
        );
        Ok(())
    }

    fn close_selection(platform: &mut Platform) {
        platform.overlay.cancel_selection();
        platform.hotkeys.unregister_temporary_escape();
        if let Err(error) = memtrim::trim() {
            tracing::warn!(%error, "Could not trim after selection");
        }
    }

    fn create_widget(
        &mut self,
        state: WidgetState,
        initial_frame_from_selection: bool,
        config: &AppConfig,
        crop: Option<&SelectionCrop>,
        platform: &mut Platform,
    ) -> Result<(), String> {
        let pinned_crop = if initial_frame_from_selection {
            Some(
                crop.filter(|crop| crop.rect == state.frame)
                    .ok_or("The frozen selection is unavailable")?,
            )
        } else {
            None
        };
        let id = state.id;
        let live = state.is_live();
        let initial_image = match pinned_crop {
            Some(crop) => Some(crop.image.as_ref().clone()),
            None => self
                .persistence
                .take_initial_image(id)
                .filter(|image| image.size == state.source_size),
        };
        platform
            .overlay
            .create_widget(WidgetWindowSpec {
                state,
                initial_image,
                wheel_opacity_step: config.widget.wheel_opacity_step,
            })
            .map_err(|error| error.to_string())?;
        if let Some(crop) = pinned_crop {
            tracing::info!(%id, live, "Pinned a region");
            if !live || config.general.restore_widgets_on_start {
                self.persistence.cache_snapshot(
                    &self.io.0,
                    id,
                    Arc::clone(&crop.image),
                    Publish::New,
                );
            }
        } else {
            self.persistence.widget_restored();
            tracing::info!(%id, live, "Restored a widget");
        }
        Ok(())
    }

    fn export(
        &self,
        request: ExportRequest,
        crop: Option<&SelectionCrop>,
        platform: &mut Platform,
    ) {
        let ExportRequest {
            request_id,
            source,
            target,
        } = request;
        let image = match source {
            ExportSource::Selection(rect, monitor) => crop
                .filter(|crop| crop.monitor == monitor && crop.rect == rect)
                .map(|crop| Arc::clone(&crop.image))
                .ok_or_else(|| "The frozen selection is unavailable".to_owned()),
            ExportSource::Widget(id) => platform
                .overlay
                .read_widget_image(id)
                .map(Arc::new)
                .map_err(|error| error.to_string()),
            ExportSource::Image(image) => Ok(Arc::from(image)),
        };
        let result = match image {
            Err(error) => Err(error),
            Ok(image) => match target {
                ExportTarget::Clipboard => platform
                    .clipboard
                    .set_image(&image)
                    .map(|()| ExportOutcome::Clipboard),
                ExportTarget::File { .. } => match self.io.0.submit_export(
                    request_id,
                    target,
                    image,
                    &platform.paths,
                    Arc::clone(&self.sink),
                ) {
                    Ok(()) => return,
                    Err(error) => Err(format!("Could not queue file export: {error}")),
                },
            },
        };
        self.sink
            .send(AppEvent::ExportFinished { request_id, result });
    }

    pub(crate) fn sync_monitors(&mut self, windows: &[WindowToken]) {
        self.cloaks.sync_monitored_windows(windows, &self.sink);
    }

    pub(crate) fn poll_monitored_minimized(
        &mut self,
        now: Instant,
    ) -> (Vec<WindowToken>, Option<Instant>) {
        self.cloaks.poll_minimized(now)
    }

    pub(crate) fn tick(&mut self, platform: &mut Platform) -> Option<Instant> {
        let now = Instant::now();
        self.persistence.apply_cached_frames(&self.overlay);
        let deadline = self.web.tick(platform, self.sink.as_ref(), now);
        let rec_deadline = self.recorder.tick(now);
        self.persistence
            .tick(&self.io.0, platform)
            .into_iter()
            .chain(deadline)
            .chain(rec_deadline)
            .min()
    }

    pub(crate) fn finish_shutdown(&self, platform: &Platform) -> ControlFlow<i32, Option<Instant>> {
        if self.web.quit_ready(platform) {
            tracing::info!("Pinlet shutdown");
            ControlFlow::Break(0)
        } else {
            ControlFlow::Continue(platform.web.next_deadline())
        }
    }

    pub(crate) fn flush(&mut self, platform: &mut Platform) {
        self.persistence.flush(&self.io.0, platform);
    }

    fn set_autostart(&mut self, enabled: bool, config: &AppConfig, platform: &mut Platform) {
        if enabled == self.autostart {
            return;
        }
        match platform.autostart.set_enabled(enabled) {
            Ok(()) => {
                self.autostart = enabled;
                tracing::info!(enabled, "Launch-at-login setting updated");
            }
            Err(error) => {
                tracing::warn!(%error, "Could not change launch at login");
                platform
                    .tray
                    .toast(ToastKind::Warn, locale::strings().autostart_failed);
                let mut corrected = config.clone();
                corrected.general.autostart = self.autostart;
                self.sink
                    .send(AppEvent::SettingsChanged(Box::new(corrected)));
            }
        }
    }

    fn register_hotkeys(&mut self, config: HotkeyConfig, platform: &mut Platform) {
        platform.hotkeys.unregister_all();
        let actions = config.active_bindings();
        let previous = std::mem::take(&mut self.registered_hotkeys);
        for (index, (action, spec)) in actions.into_iter().enumerate() {
            match platform.hotkeys.register(action, spec) {
                Ok(()) => self.registered_hotkeys[index] = Some(spec),
                Err(reason) => {
                    tracing::warn!(%spec, ?reason, "Could not register hotkey");
                    self.sink.send(AppEvent::HotkeyRegistrationFailed {
                        action,
                        spec,
                        reason,
                    });
                }
            }
        }
        // Give the requested bindings priority before trying to restore an old one.
        for (index, (action, _)) in actions.into_iter().enumerate() {
            if let (None, Some(old)) = (self.registered_hotkeys[index], previous[index]) {
                match platform.hotkeys.register(action, old) {
                    Ok(()) => self.registered_hotkeys[index] = Some(old),
                    Err(error) => tracing::warn!(%old, %error, "Could not restore prior hotkey"),
                }
            }
        }
    }
}
