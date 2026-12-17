use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

fn set_companion(_platform: &mut Platform, _config: &AppConfig, _enabled: bool) -> CompanionState {
    CompanionState::Off
}

use pinlet_core::{
    config::{AppConfig, ThemePref, WebRestoreMode},
    controller::{
        AppEvent, CompanionState, GeometryCommit, ToastKind, WebCommand, WebCreate, WebErrorInfo,
        WebEvent, WidgetEvent,
    },
    geometry::ScreenRect,
    web::picker::PickerOutcome,
    widget::{SourceHealth, WidgetId, WidgetState},
};
use pinlet_platform::{
    web::{WebEngineState, WebPickRequest, WebRuntimeInfo},
    EventSink, Platform, WidgetPatch,
};

#[cfg(test)]
#[path = "web_executor_tests.rs"]
mod tests;

const RESTORE_SPACING: Duration = Duration::from_millis(150);
const WHEEL_SETTLE: Duration = Duration::from_millis(120);

#[derive(Default)]
pub(crate) struct WebExecutor {
    ids: HashSet<WidgetId>,
    startup: HashSet<WidgetId>,
    load: VecDeque<WebCreate>,
    load_at: Option<Instant>,
    waiting_for_environment: bool,
    wheel_for: Option<WidgetId>,
    wheels: HashMap<WidgetId, (Instant, f32, ScreenRect)>,
    pub quitting: bool,
}

impl WebExecutor {
    pub fn observe_event(&mut self, event: &AppEvent) {
        self.wheel_for = match event {
            AppEvent::Widget {
                id,
                event: WidgetEvent::ScaleWheel { .. },
            } => Some(*id),
            _ => None,
        };
        if let AppEvent::Web(WebEvent::CreateFailed { id, .. }) = event {
            self.ids.remove(id);
            self.wheels.remove(id);
        }
    }

    pub fn startup(
        &mut self,
        widgets: &[WidgetState],
        config: &AppConfig,
        platform: &mut Platform,
    ) {
        self.saved_widgets(widgets, platform);
        if config.web.restore_mode == WebRestoreMode::Immediate && config.web.enabled {
            self.startup.extend(
                widgets
                    .iter()
                    .filter(|w| w.web_clip().is_some())
                    .map(|w| w.id),
            );
            if !self.startup.is_empty() {
                discover_runtime(platform);
            }
        }
    }

    pub fn saved_widgets(&self, widgets: &[WidgetState], platform: &mut Platform) {
        platform.web.set_saved_hosts(
            widgets
                .iter()
                .filter_map(WidgetState::web_clip)
                .map(|clip| clip.url.host().to_owned())
                .collect(),
        );
    }

    pub fn routed(&self, id: WidgetId) -> bool {
        self.ids.contains(&id)
    }

    pub fn patch(&mut self, id: WidgetId, patch: WidgetPatch, platform: &mut Platform) {
        if let Some(request) = self.load.iter_mut().find(|request| request.state.id == id) {
            let state = &mut request.state;
            state.frame = patch.frame.unwrap_or(state.frame);
            state.opacity = patch.opacity.unwrap_or(state.opacity);
            state.always_on_top = patch.always_on_top.unwrap_or(state.always_on_top);
            state.interaction = patch.interaction.unwrap_or(state.interaction);
            state.visible = patch.visible.unwrap_or(state.visible);
            state.lock_aspect = patch.lock_aspect.unwrap_or(state.lock_aspect);
            if let Some(title) = patch.title {
                state.title = title;
            }
            if let Some(health) = patch.health {
                state.health = health;
            }
        } else {
            platform.web.apply_patch(id, patch);
        }
    }

    pub fn destroy(&mut self, id: WidgetId, platform: &mut Platform) -> bool {
        if !self.ids.remove(&id) {
            return false;
        }
        self.load.retain(|request| request.state.id != id);
        if self.load.is_empty() {
            self.load_at = None;
        }
        self.wheels.remove(&id);
        platform.web.destroy(id);
        true
    }

    pub fn run(
        &mut self,
        command: WebCommand,
        config: &AppConfig,
        platform: &mut Platform,
        sink: &dyn EventSink,
    ) {
        match command {
            WebCommand::Create(request) => {
                let id = request.state.id;
                self.ids.insert(id);
                if self.startup.remove(&id) {
                    self.enqueue_restore(*request, Instant::now());
                } else {
                    create(*request, platform, sink);
                }
            }
            WebCommand::ApplyGeometry {
                id,
                k,
                frame,
                commit,
            } => {
                if let Some(request) = self.load.iter_mut().find(|request| request.state.id == id) {
                    request.state.frame = frame;
                    request.state.recompute_scale();
                } else {
                    let commit = if self.wheel_for == Some(id) && commit == GeometryCommit::Final {
                        self.wheels
                            .insert(id, (Instant::now() + WHEEL_SETTLE, k, frame));
                        GeometryCommit::Live
                    } else {
                        self.wheels.remove(&id);
                        commit
                    };
                    platform.web.apply_geometry(id, k, frame, commit);
                }
            }
            WebCommand::SetInputMode { id, mode, effects } => {
                platform.web.set_input_mode(id, mode, &effects)
            }
            WebCommand::Nav { id, action } => platform.web.navigate(id, action),
            WebCommand::SetMuted { id, muted } => {
                if let Some(request) = self.load.iter_mut().find(|request| request.state.id == id) {
                    request.state.is_muted = muted;
                    if let pinlet_core::widget::WidgetMode::Live(
                        pinlet_core::widget::LiveSource::WebClip(spec),
                    ) = &mut request.state.mode
                    {
                        spec.muted = muted;
                    }
                } else {
                    platform.web.set_muted(id, muted);
                }
            }
            WebCommand::SyncCookies { id, cookies } => platform.web.sync_cookies(id, cookies),
            WebCommand::ToggleInteractiveAtCursor => platform.web.toggle_interactive_at_cursor(),
            WebCommand::ProbeActiveBrowser => {
                let target = pinlet_platform_windows::browser_probe::probe_foreground_target();
                sink.send(AppEvent::Web(WebEvent::ForegroundProbed(target)));
            }
            WebCommand::ReadClipboardForPicker => {
                sink.send(AppEvent::Web(WebEvent::ClipboardText(
                    platform.clipboard.get_text().ok().flatten(),
                )));
            }
            WebCommand::PromptWebUrl => platform.ui.open_url_prompt(),
            WebCommand::BeginPicker { url } => {
                self.begin_picker(Some(url), config, platform, sink);
            }
            WebCommand::BeginBuiltInPicker { initial_url } => {
                self.begin_picker(initial_url, config, platform, sink);
            }
            WebCommand::CancelPicker => {
                platform.ui.close_url_prompt();
                platform.web_picker.cancel();
            }
            WebCommand::CapturePreview { id, request_id } => {
                platform.web.capture_preview(id, request_id)
            }
            WebCommand::ReplyIngress { conn, reply } => platform.ingress.reply(conn, reply),
            WebCommand::SetCompanion { enabled } => {
                let state = set_companion(platform, config, enabled);
                sink.send(AppEvent::Web(WebEvent::CompanionState(state)));
            }
            WebCommand::ClearWebData { scope } => platform.web.clear_data(scope),
            WebCommand::OpenExternal { url } => {
                if let Err(error) = pinlet_platform_windows::runtime::open_web_url(&url) {
                    tracing::warn!(%error, "Could not open a link in the browser");
                    platform.tray.toast(
                        ToastKind::Warn,
                        pinlet_platform_windows::system::locale::strings().open_link_failed,
                    );
                }
            }
            WebCommand::CopyUrl { url } => {
                if platform.clipboard.set_text(url.as_str()).is_err() {
                    platform.tray.toast(
                        ToastKind::Warn,
                        pinlet_platform_windows::system::locale::strings().copy_link_failed,
                    );
                }
            }
            WebCommand::Shutdown => self.shutdown(platform),
        }
    }

    fn begin_picker(
        &self,
        url: Option<pinlet_core::web::WebUrl>,
        config: &AppConfig,
        platform: &mut Platform,
        sink: &dyn EventSink,
    ) {
        let dark_mode = match config.appearance.theme {
            ThemePref::Dark => true,
            ThemePref::Light => false,
            ThemePref::System => pinlet_platform_windows::system::theme::app_theme()
                .map(|theme| theme == pinlet_ui::Theme::dark())
                .unwrap_or(true),
        };
        let result = pinlet_platform_windows::runtime::web_picker_monitor().and_then(|monitor| {
            let rgb = u32::from_str_radix(config.appearance.accent_hex.trim_start_matches('#'), 16)
                .unwrap_or(0x4c8dff);
            let [_, r, g, b] = rgb.to_be_bytes();
            platform
                .web_picker
                .begin(WebPickRequest {
                    url,
                    monitor,
                    accent: [r, g, b],
                    web: config.web.as_ref().clone(),
                    launcher_style: config.general.widget_launcher_style,
                    dark_mode,
                    is_muted: false,
                    always_on_top: config.general.default_always_on_top,
                })
                .map_err(|error| error.to_string())
        });
        if let Err(error) = result {
            sink.send(AppEvent::Web(WebEvent::PickerOutcome(
                PickerOutcome::Failed(error),
            )));
        }
    }

    pub fn tick(
        &mut self,
        platform: &mut Platform,
        sink: &dyn EventSink,
        now: Instant,
    ) -> Option<Instant> {
        if let Some(request) = self.take_restore(now, platform.web.engine_state()) {
            create(request, platform, sink);
        }
        if !self.load.is_empty() && platform.web.engine_state() == WebEngineState::Warming {
            self.waiting_for_environment = true;
        }
        self.wheels.retain(|&id, (at, k, frame)| {
            if *at <= now {
                platform
                    .web
                    .apply_geometry(id, *k, *frame, GeometryCommit::Final);
                false
            } else {
                true
            }
        });
        self.load_at
            .filter(|_| !self.waiting_for_environment)
            .into_iter()
            .chain(self.wheels.values().map(|(at, _, _)| *at))
            .min()
    }

    fn enqueue_restore(&mut self, request: WebCreate, now: Instant) {
        self.load.push_back(request);
        self.load_at.get_or_insert(now);
    }

    fn take_restore(&mut self, now: Instant, engine: WebEngineState) -> Option<WebCreate> {
        let deadline = self.load_at?;
        if engine == WebEngineState::Warming {
            self.waiting_for_environment = true;
            return None;
        }
        if std::mem::take(&mut self.waiting_for_environment) {
            self.load_at = Some(now + RESTORE_SPACING);
            return None;
        }
        if now < deadline {
            return None;
        }
        let request = self.load.pop_front();
        self.load_at = (!self.load.is_empty()).then(|| now + RESTORE_SPACING);
        request
    }

    pub fn shutdown(&mut self, platform: &mut Platform) {
        if self.quitting {
            return;
        }
        self.load.clear();
        self.load_at = None;
        self.wheels.clear();
        platform.ui.close_url_prompt();
        platform.web.shutdown();
        self.quitting = true;
    }

    pub fn quit_ready(&self, platform: &Platform) -> bool {
        self.quitting && platform.web.engine_state() == WebEngineState::Cold
    }
}

pub(crate) fn discover_runtime(platform: &mut Platform) {
    let runtime = platform.web.runtime_info();
    platform.ui.set_web_runtime(&runtime);
    match runtime {
        WebRuntimeInfo::Available { version } => {
            platform.capabilities.web_widgets = true;
            platform.capabilities.web_runtime_version = Some(version);
        }
        WebRuntimeInfo::Missing | WebRuntimeInfo::Disabled => {
            if platform.capabilities.web_widgets {
                tracing::info!("Microsoft Edge WebView2 Runtime is unavailable");
            }
            platform.capabilities.web_widgets = false;
            platform.capabilities.web_runtime_version = None;
        }
    }
}

pub(crate) fn dormant(widget: &WidgetState) -> bool {
    widget.web_clip().is_some() && widget.health == SourceHealth::PausedByUser
}

fn create(request: WebCreate, platform: &mut Platform, sink: &dyn EventSink) {
    let id = request.state.id;
    if let Err(error) = platform.web.create(request) {
        sink.send(AppEvent::Web(WebEvent::CreateFailed {
            id,
            error: WebErrorInfo {
                message: error.to_string(),
            },
        }));
    }
}
