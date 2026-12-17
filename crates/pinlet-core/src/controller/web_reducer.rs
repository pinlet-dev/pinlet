use crate::{
    config::WebRestoreMode,
    geometry::ScreenRect,
    hotkey::HotkeyAction,
    i18n::format_text,
    web::{
        cookie::CookieRecord,
        input_mode::{EnterVia, ExitReason, ModeRequest, WebInputMode},
        picker::{HandoffToken, PickerOutcome},
        WebClipSpec, WebUrl,
    },
    widget::{SourceHealth, WidgetId, WidgetState},
};

use super::{
    web_state::{PickerView, WebNotice},
    widgets::patch,
    AppCommand, AppController, CompanionState, EngineView, Interactive, PageEvent, ToastKind,
    WebCommand, WebCreate, WebEvent, WidgetPatch,
};

impl AppController {
    pub(super) fn web_event(&mut self, event: WebEvent) -> Vec<AppCommand> {
        match event {
            WebEvent::PlatformWork | WebEvent::ProbeRuntime | WebEvent::OpenExtensionFolder => {
                Vec::new()
            }
            WebEvent::ClearProfile => vec![AppCommand::Web(WebCommand::ClearWebData {
                scope: super::ClearScope::AllSites,
            })],
            WebEvent::OpenRuntimePage => self.web_runtime_download(),
            WebEvent::Notice { kind, message } => {
                self.web_notice_once(WebNotice::Engine, kind, message)
            }
            WebEvent::LocalizedNotice { kind, message } => {
                self.web_notice_once(WebNotice::Engine, kind, message.text(self.strings()))
            }
            WebEvent::RegionResized { id, frame, region } => {
                self.web_reveal_region(id, frame, region)
            }
            WebEvent::Engine(engine) => self.web_engine_event(engine),
            WebEvent::Created { id } => self.web_created(id),
            WebEvent::CreateFailed { id, error } => self.web_create_failed(id, error),
            WebEvent::Page { id, event } => self.web_page_event(id, event),
            WebEvent::Mode { id, req } => self.web_mode(id, req),
            WebEvent::ClipRequested { conn, req } => self.web_clip_requested(conn, *req),
            WebEvent::PickerOutcome(outcome) => self.web_picker_outcome(outcome),
            WebEvent::Preview { request_id, result } => self.web_preview(request_id, result),
            WebEvent::CookiesApplied { .. } => Vec::new(),
            WebEvent::CompanionState(state) => self.web_companion_state(state),
            WebEvent::ClipboardText(text) => self.web_clipboard(text.as_deref()),
            WebEvent::CookieRefreshRequested { conn, req } => {
                self.web_refresh_requested(conn, *req)
            }
            WebEvent::BrowserProbed(target) => self.handle_browser_probed(target),
            WebEvent::ForegroundProbed(target) => self.handle_foreground_probed(target),
            WebEvent::UrlPromptSubmitted(url) => self.web_url_prompt_submitted(url),
            WebEvent::UrlPromptCancelled => {
                self.state.web.url_prompt_pending = false;
                Vec::new()
            }
        }
    }

    pub(super) fn web_hotkey(&mut self, action: HotkeyAction) -> Vec<AppCommand> {
        match action {
            HotkeyAction::BeginWebSelection => {
                if !self.web_picker_available()
                    || self.state.web.clipboard_pending
                    || self.state.web.browser_probe_pending
                    || self.state.web.url_prompt_pending
                {
                    Vec::new()
                } else if !self.web_runtime_available() {
                    self.web_runtime_notice()
                } else {
                    self.state.web.browser_probe_pending = true;
                    vec![AppCommand::Web(WebCommand::ProbeActiveBrowser)]
                }
            }
            HotkeyAction::ToggleWebInteractive => {
                vec![AppCommand::Web(WebCommand::ToggleInteractiveAtCursor)]
            }
            HotkeyAction::BeginSelection => self.web_cancel_picker(),
            HotkeyAction::ToggleVisibilityAll
            | HotkeyAction::ToggleClickThroughAll
            | HotkeyAction::BeginScreenAnnotate => Vec::new(),
        }
    }

    pub(super) fn web_picker_busy(&self) -> bool {
        self.state.web.picker == PickerView::Active
    }

    pub(super) fn web_cancel_picker(&mut self) -> Vec<AppCommand> {
        self.state.web.clipboard_pending = false;
        self.state.web.browser_probe_pending = false;
        self.state.web.url_prompt_pending = false;
        if self.web_picker_busy() {
            self.state.web.picker = PickerView::Idle;
            vec![AppCommand::Web(WebCommand::CancelPicker)]
        } else {
            Vec::new()
        }
    }

    fn web_picker_available(&self) -> bool {
        self.state.interactive == Interactive::Idle && !self.web_picker_busy()
    }

    fn web_clipboard(&mut self, text: Option<&str>) -> Vec<AppCommand> {
        if !std::mem::take(&mut self.state.web.clipboard_pending) || !self.web_picker_available() {
            return Vec::new();
        }
        if !self.web_runtime_available() {
            return self.web_runtime_notice();
        }
        let parsed = text.and_then(|raw| {
            WebUrl::from_clipboard_text(raw).or_else(|| crate::web::normalize_browser_url(raw))
        });
        if let Some(url) = parsed {
            let mut commands = self.web_exit_interactive(ExitReason::OtherWidgetEntered);
            self.state.web.picker = PickerView::Active;
            self.state.web.picker_is_muted = false;
            self.state.web.picker_always_on_top = self.state.config.general.default_always_on_top;
            commands.push(AppCommand::Web(WebCommand::BeginPicker { url }));
            commands
        } else {
            self.state.web.url_prompt_pending = true;
            vec![AppCommand::Web(WebCommand::PromptWebUrl)]
        }
    }

    fn web_url_prompt_submitted(&mut self, url: WebUrl) -> Vec<AppCommand> {
        self.state.web.url_prompt_pending = false;
        if !self.web_picker_available() {
            return Vec::new();
        }
        if !self.web_runtime_available() {
            return self.web_runtime_notice();
        }
        let mut commands = self.web_exit_interactive(ExitReason::OtherWidgetEntered);
        self.state.web.picker = PickerView::Active;
        self.state.web.picker_is_muted = false;
        self.state.web.picker_always_on_top = self.state.config.general.default_always_on_top;
        commands.push(AppCommand::Web(WebCommand::BeginPicker { url }));
        commands
    }

    fn web_picker_outcome(&mut self, outcome: PickerOutcome) -> Vec<AppCommand> {
        if !self.web_picker_busy() {
            return Vec::new();
        }
        self.state.web.picker = PickerView::Idle;
        match outcome {
            PickerOutcome::Cancelled => Vec::new(),
            PickerOutcome::Failed(reason) => vec![AppCommand::Toast(
                ToastKind::Error,
                format_text(self.strings().picker_failed, reason),
            )],
            PickerOutcome::Completed {
                clip,
                frame,
                k0,
                handoff,
                modifiers: _,
            } => {
                let mut commands = self.web_pin_from_picker(*clip, frame, k0, handoff);
                if handoff.is_some()
                    && !commands
                        .iter()
                        .any(|cmd| matches!(cmd, AppCommand::Web(WebCommand::Create(_))))
                {
                    commands.insert(0, AppCommand::Web(WebCommand::CancelPicker));
                }
                commands
            }
        }
    }

    fn web_pin_from_picker(
        &mut self,
        clip: WebClipSpec,
        frame: ScreenRect,
        k0: f32,
        handoff: Option<HandoffToken>,
    ) -> Vec<AppCommand> {
        if !self.web_runtime_available() {
            return self.web_runtime_notice();
        }
        if self.web_widget_limit_reached() {
            return vec![AppCommand::Toast(
                ToastKind::Warn,
                self.strings().web_widget_limit.into(),
            )];
        }
        let Ok(clip) = clip.validated() else {
            return vec![AppCommand::Toast(
                ToastKind::Warn,
                self.strings().invalid_web_selection.into(),
            )];
        };
        if frame.is_empty() || !k0.is_finite() || k0 <= 0.0 {
            return vec![AppCommand::Toast(
                ToastKind::Warn,
                self.strings().invalid_web_placement.into(),
            )];
        }
        let frame = self.state.desktop.clamp_rect_visible(&frame);
        let is_muted = clip.muted;
        let Some((id, create)) =
            self.web_create_clip(clip, frame, k0, Vec::new(), handoff, is_muted)
        else {
            return vec![AppCommand::Toast(
                ToastKind::Error,
                self.strings().no_widget_ids.into(),
            )];
        };
        if self.state.config.web.interactive_after_pick {
            self.state.web.enter_after_create.insert(id);
        }
        let mut commands = vec![create];
        self.append_widget_list_changes(&mut commands);
        commands
    }

    pub(super) fn web_create_clip(
        &mut self,
        mut spec: WebClipSpec,
        frame: ScreenRect,
        k0: f32,
        cookies: Vec<CookieRecord>,
        handoff: Option<HandoffToken>,
        is_muted: bool,
    ) -> Option<(WidgetId, AppCommand)> {
        let id = self.widget_ids.alloc();
        if id == WidgetId::EXHAUSTED {
            return None;
        }
        spec.muted = is_muted;
        let mut widget = WidgetState::from_web_clip(
            id,
            spec,
            frame,
            k0,
            &self.state.config.widget,
            self.now_unix_ms,
        );
        widget.always_on_top = self.state.config.general.default_always_on_top;
        Some((id, self.web_start_widget(widget, cookies, handoff)))
    }

    fn web_start_widget(
        &mut self,
        widget: WidgetState,
        cookies: Vec<CookieRecord>,
        handoff: Option<HandoffToken>,
    ) -> AppCommand {
        let id = widget.id;
        self.state.widgets.insert(widget.clone());
        self.state.web.modes.insert(id, WebInputMode::Pin);
        self.state.web.awaiting_creation.insert(id);
        AppCommand::Web(WebCommand::Create(Box::new(WebCreate {
            state: widget,
            cookies,
            handoff,
            wheel_opacity_step: self.state.config.widget.wheel_opacity_step,
            web: (*self.state.config.web).clone(),
        })))
    }

    pub(super) fn web_restore_widget(
        &mut self,
        mut widget: WidgetState,
        commands: &mut Vec<AppCommand>,
    ) {
        let available = self.web_runtime_available();
        if available
            && self.state.config.web.restore_mode == WebRestoreMode::Immediate
            && !self.web_widget_limit_reached()
        {
            self.state.web.restoring.insert(widget.id);
            commands.push(self.web_start_widget(widget, Vec::new(), None));
        } else {
            widget.health = SourceHealth::PausedByUser;
            self.state.widgets.insert(widget);
            if !available {
                commands.extend(self.web_runtime_notice());
            }
        }
    }

    pub(super) fn web_load_dormant(&mut self, id: WidgetId) -> Option<Vec<AppCommand>> {
        let mut widget = self.state.widgets.get(id)?.clone();
        if widget.web_clip().is_none() || self.state.web.modes.contains_key(&id) {
            return None;
        }
        if !self.web_runtime_available() {
            return Some(self.web_runtime_notice());
        }
        if self.web_widget_limit_reached() {
            return Some(vec![AppCommand::Toast(
                ToastKind::Warn,
                self.strings().web_widget_limit.into(),
            )]);
        }
        widget.visible = true;
        widget.health = SourceHealth::Ok;
        self.state.web.restoring.insert(id);
        let mut commands = vec![self.web_start_widget(widget, Vec::new(), None)];
        self.append_widget_list_changes(&mut commands);
        Some(commands)
    }

    /// Uses the same registry, validation and persistence path as the normal web entries.
    pub fn create_debug_web_clip(
        &mut self,
        clip: WebClipSpec,
        frame: ScreenRect,
    ) -> Vec<AppCommand> {
        if self.state.lifecycle != super::Lifecycle::Running {
            return Vec::new();
        }
        if !self.web_runtime_available() {
            return self.web_runtime_notice();
        }
        if self.web_widget_limit_reached() || frame.is_empty() {
            return vec![AppCommand::Toast(
                ToastKind::Warn,
                self.strings().place_web_widget_failed.into(),
            )];
        }
        let Ok(clip) = clip.validated() else {
            return vec![AppCommand::Toast(
                ToastKind::Warn,
                self.strings().invalid_web_selection.into(),
            )];
        };
        let frame = self.state.desktop.clamp_rect_visible(&frame);
        let k = crate::web::portal::k_for_frame(&clip.region, frame.w);
        let is_muted = self.state.config.web.mute_by_default;
        let Some((_, create)) = self.web_create_clip(clip, frame, k, Vec::new(), None, is_muted)
        else {
            return vec![AppCommand::Toast(
                ToastKind::Error,
                self.strings().no_widget_ids.into(),
            )];
        };
        let mut commands = vec![create];
        self.append_widget_list_changes(&mut commands);
        commands
    }

    pub(super) fn web_runtime_available(&self) -> bool {
        self.capabilities.web_widgets && self.state.config.web.enabled
    }

    pub(super) fn web_widget_limit_reached(&self) -> bool {
        self.state.web.modes.len() >= self.state.config.web.max_widgets as usize
    }

    pub(super) fn web_persisted_widgets(&self) -> Vec<WidgetState> {
        self.state
            .widgets
            .iter()
            .filter(|widget| {
                self.state
                    .web
                    .pending_clips
                    .values()
                    .all(|pending| pending.id != widget.id)
            })
            .cloned()
            .collect()
    }

    pub(super) fn web_hotkey_label(&self) -> Option<String> {
        let hotkeys = &self.state.config.hotkeys;
        Some(if hotkeys.begin_web_selection == hotkeys.begin_selection {
            self.strings().hotkey_unavailable.to_owned()
        } else {
            hotkeys.begin_web_selection.to_string()
        })
    }

    pub(super) fn web_open_settings(&mut self) -> Vec<AppCommand> {
        let mut commands = self.web_exit_interactive(ExitReason::OtherWidgetEntered);
        commands.extend(self.web_cancel_picker());
        self.state.settings_open = true;
        commands.push(AppCommand::OpenSettings {
            config: Box::new(self.state.config.clone()),
            widgets: self.state.widgets.iter().cloned().collect(),
        });
        commands
    }

    pub(super) fn web_notice_once(
        &mut self,
        topic: WebNotice,
        kind: ToastKind,
        message: &str,
    ) -> Vec<AppCommand> {
        if self.state.web.notices.insert((topic, message.to_owned())) {
            vec![AppCommand::Toast(kind, message.to_owned())]
        } else {
            Vec::new()
        }
    }

    fn web_engine_event(&mut self, engine: EngineView) -> Vec<AppCommand> {
        let mut commands = match &engine {
            EngineView::Failed { reason } => {
                let mut commands = self.web_exit_interactive(ExitReason::EngineLost);
                let message = format_text(self.strings().engine_failed, reason);
                commands.extend(self.web_notice_once(
                    WebNotice::Engine,
                    ToastKind::Error,
                    &message,
                ));
                commands
            }
            EngineView::Cold | EngineView::Warming | EngineView::Warm | EngineView::Draining => {
                Vec::new()
            }
        };
        self.state.web.engine = engine;
        self.append_settings_widgets(&mut commands);
        commands
    }

    fn web_companion_state(&mut self, state: CompanionState) -> Vec<AppCommand> {
        let mut commands = Vec::new();
        if let CompanionState::Error(reason) = &state {
            let message = format_text(self.strings().companion_failed, reason);
            commands.extend(self.web_notice_once(WebNotice::Companion, ToastKind::Error, &message));
        }
        self.state.web.companion = state;
        self.append_settings_widgets(&mut commands);
        commands
    }

    fn web_page_event(&mut self, id: WidgetId, event: PageEvent) -> Vec<AppCommand> {
        match event {
            PageEvent::Title(title) => self.web_page_title(id, title),
            PageEvent::NavStarted => Vec::new(),
            PageEvent::NavDone => self.web_page_health(id, SourceHealth::Ok),
            PageEvent::NavFailed { code } => self.web_page_health(
                id,
                SourceHealth::CaptureLost {
                    reason: format!("Navigation failed ({code})"),
                },
            ),
            PageEvent::ProcessFailed { kind } => self.web_page_health(
                id,
                SourceHealth::CaptureLost {
                    reason: format!("Web process failed: {kind}"),
                },
            ),
            PageEvent::Crashed => self.web_page_health(
                id,
                SourceHealth::CaptureLost {
                    reason: "Web page crashed".into(),
                },
            ),
        }
    }

    fn web_page_title(&mut self, id: WidgetId, title: String) -> Vec<AppCommand> {
        let Some(widget) = self.state.widgets.get_mut(id) else {
            return Vec::new();
        };
        let crate::widget::WidgetMode::Live(crate::widget::LiveSource::WebClip(spec)) =
            &mut widget.mode
        else {
            return Vec::new();
        };
        let fallback = format!("Widget {}", id.0);
        let previous = if spec.title_hint.is_empty() {
            &fallback
        } else {
            &spec.title_hint
        };
        let title: String = title.trim().chars().take(128).collect();
        if widget.title != *previous || title.is_empty() || widget.title == title {
            return Vec::new();
        }
        widget.title.clone_from(&title);
        spec.title_hint = title;
        let mut commands = Vec::new();
        self.append_widget_list_changes(&mut commands);
        commands
    }

    fn web_page_health(&mut self, id: WidgetId, health: SourceHealth) -> Vec<AppCommand> {
        let Some(widget) = self
            .state
            .widgets
            .get_mut(id)
            .filter(|w| w.web_clip().is_some())
        else {
            return Vec::new();
        };
        if widget.health == health || widget.health == SourceHealth::PausedByUser {
            return Vec::new();
        }
        widget.health = health.clone();
        let mut commands = if health == SourceHealth::Ok {
            Vec::new()
        } else {
            self.web_mode(id, ModeRequest::Exit(ExitReason::EngineLost))
        };
        commands.push(patch(
            id,
            WidgetPatch {
                health: Some(health),
                ..WidgetPatch::default()
            },
        ));
        self.append_settings_widgets(&mut commands);
        commands
    }

    pub(super) fn web_before_quit(&mut self, commands: &mut Vec<AppCommand>) -> bool {
        let shutdown = self.state.widgets.iter().any(|w| w.web_clip().is_some())
            || self.web_picker_busy()
            || self.state.config.web.companion.enabled
            || self.state.web.companion != CompanionState::Off
            || self.state.web.engine != EngineView::Cold;
        commands.extend(self.web_cancel_picker());
        if self.state.config.web.companion.enabled
            || self.state.web.companion != CompanionState::Off
        {
            commands.push(AppCommand::Web(WebCommand::SetCompanion { enabled: false }));
        }
        commands.extend(self.web_exit_interactive(ExitReason::WidgetClosing));
        shutdown
    }

    pub(super) fn web_finish_quit(&mut self, shutdown: bool, commands: &mut Vec<AppCommand>) {
        if shutdown {
            commands.push(AppCommand::Web(WebCommand::Shutdown));
        }
        self.state.web = Default::default();
    }

    pub(super) fn web_maybe_enter_after_create(&mut self, id: WidgetId) -> Vec<AppCommand> {
        if self.state.web.enter_after_create.remove(&id) {
            self.web_mode(id, ModeRequest::Enter(EnterVia::Picker))
        } else {
            Vec::new()
        }
    }
}
