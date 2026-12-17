#[path = "engine_creation.rs"]
mod creation;
#[path = "engine_input.rs"]
mod input;
#[path = "engine_lifecycle.rs"]
mod lifecycle;
#[path = "engine_picker.rs"]
mod picker;
#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;

use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet, VecDeque},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use pinlet_core::{
    config::WebConfig,
    controller::{AppEvent, EngineView, ToastKind, WebErrorInfo, WebEvent},
    hotkey::HotkeySpec,
    i18n::NoticeText,
    widget::{WidgetId, WidgetState},
};
use pinlet_platform::{
    web::{GeometryCommit, WebCreate, WebEngineState, WebError, WebRuntimeInfo},
    EventSink, PlatformPaths, WidgetPatch,
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2CompositionController, ICoreWebView2Controller, ICoreWebView2Environment,
};
use windows::core::{Error, Interface, Result};

use crate::{gfx::GfxDevice, win_util::raii::ComScope};

use super::{
    callbacks::{CallbackQueue, HostEvent, Reply},
    host::WebWidgetHost,
    lease::{Lease, Leases},
    phase::{Acquire, EnginePhaseMachine, PhaseTimeout, CREATION_TIMEOUT},
    profile, runtime_probe,
    session_cookies::Checkpoint,
    teardown::{ExitObserver, TeardownStep},
    window::WebWidgetWindow,
};

type EnvironmentReply = Reply<Result<ICoreWebView2Environment>>;
type ControllerReply = Reply<Result<ICoreWebView2CompositionController>>;

pub(super) struct EngineCore {
    pub hosts: HashMap<WidgetId, WebWidgetHost>,
    pub saved_hosts: HashSet<String>,
    pub click_through_shortcut: Option<HotkeySpec>,
    picker: picker::PickerSessions,
    sink: Arc<dyn EventSink>,
    queue: Rc<CallbackQueue>,
    paths: PlatformPaths,
    runtime: OnceCell<WebRuntimeInfo>,
    phase: EnginePhaseMachine,
    leases: Leases,
    waiting: VecDeque<(WebCreate, Lease)>,
    creating: HashMap<WidgetId, Pending>,
    retained: Option<WebWidgetHost>,
    environment_reply: Option<Rc<EnvironmentReply>>,
    environment: Option<ICoreWebView2Environment>,
    exit_observer: Option<ExitObserver>,
    browser_pid: Option<u32>,
    config: WebConfig,
    gfx: Option<Arc<GfxDevice>>,
    sta: Option<ComScope>,
    steps: VecDeque<TeardownStep>,
    stage_deadline: Option<Instant>,
    quit_deadline: Option<Instant>,
    checkpoint: Option<Checkpoint>,
    periodic_at: Option<Instant>,
    periodic_timeout: Option<Instant>,
    clear_reply: Option<Rc<Reply<Result<()>>>>,
    activation_seq: u64,
}

struct Pending {
    request: WebCreate,
    lease: Lease,
    window: WebWidgetWindow,
    reply: Rc<ControllerReply>,
    deadline: Instant,
    cancelled: bool,
}

impl EngineCore {
    pub fn set_muted(&mut self, id: WidgetId, muted: bool) {
        if let Some(host) = self.hosts.get_mut(&id) {
            let result = host.set_muted(muted);
            host.log(result);
        } else if let Some(pending) = self.creating.get_mut(&id) {
            set_state_muted(&mut pending.request.state, muted);
        } else if let Some((req, _)) = self.waiting.iter_mut().find(|(req, _)| req.state.id == id) {
            set_state_muted(&mut req.state, muted);
        }
    }

    pub fn sync_cookies(
        &mut self,
        id: WidgetId,
        cookies: Vec<pinlet_core::web::cookie::CookieRecord>,
    ) {
        if let Some(host) = self.hosts.get_mut(&id) {
            host.refresh_cookies(cookies, self.config.companion.cookie_policy);
        }
    }

    pub fn new(paths: PlatformPaths, sink: Arc<dyn EventSink>) -> Self {
        Self {
            hosts: HashMap::new(),
            saved_hosts: HashSet::new(),
            click_through_shortcut: None,
            picker: picker::PickerSessions::default(),
            queue: CallbackQueue::new(Arc::clone(&sink)),
            paths,
            sink,
            runtime: OnceCell::new(),
            phase: EnginePhaseMachine::Cold,
            leases: Leases::default(),
            waiting: VecDeque::new(),
            creating: HashMap::new(),
            retained: None,
            environment_reply: None,
            environment: None,
            exit_observer: None,
            browser_pid: None,
            config: WebConfig::default(),
            gfx: None,
            sta: None,
            steps: VecDeque::new(),
            stage_deadline: None,
            quit_deadline: None,
            checkpoint: None,
            periodic_at: None,
            periodic_timeout: None,
            clear_reply: None,
            activation_seq: 0,
        }
    }

    pub fn runtime_info(&self) -> WebRuntimeInfo {
        self.runtime.get_or_init(runtime_probe::probe).clone()
    }

    pub fn state(&self) -> WebEngineState {
        self.phase.view()
    }

    pub fn create(&mut self, mut request: WebCreate) -> std::result::Result<(), WebError> {
        if !request.web.enabled || self.quit_deadline.is_some() {
            return Err(WebError::Unsupported(
                "web widget creation is unavailable".into(),
            ));
        }
        if self.runtime_info() == WebRuntimeInfo::Missing {
            return Err(WebError::RuntimeMissing);
        }
        let id = request.state.id;
        if self.hosts.contains_key(&id)
            || self.creating.contains_key(&id)
            || self.waiting.iter().any(|(req, _)| req.state.id == id)
        {
            return Err(WebError::Controller("widget ID already registered".into()));
        }
        let clip = request
            .state
            .web_clip()
            .cloned()
            .and_then(|clip| clip.validated().ok())
            .ok_or_else(|| WebError::Blocked("invalid web clip".into()))?;
        request.state.mode = pinlet_core::widget::WidgetMode::Live(
            pinlet_core::widget::LiveSource::WebClip(Box::new(clip)),
        );
        request.web = request.web.validated();
        let now = Instant::now();
        let previous = self.state();
        let handoff = request
            .handoff
            .take()
            .and_then(|token| self.picker.take_handoff(token));
        let widget_leases = self
            .leases
            .count()
            .saturating_sub(usize::from(self.picker.has_lease()) + usize::from(handoff.is_some()));
        let action = self
            .phase
            .acquire(now, widget_leases, request.web.max_widgets)?;
        if self.phase != EnginePhaseMachine::Closing {
            self.config = request.web.clone();
        }
        self.post_phase(previous);
        if let Some(source) = handoff.filter(|_| action == Acquire::Reuse) {
            match self.try_handoff(source, request.clone()) {
                Ok(()) => return Ok(()),
                Err(error) => {
                    tracing::warn!(code = ?error.code(), "Web picker handoff fell back to navigation")
                }
            }
        }
        self.waiting.push_back((request, self.leases.acquire()));
        match action {
            Acquire::Start => {
                if let Err(error) = self.start_environment() {
                    self.fail_environment(error, now);
                }
            }
            Acquire::Reuse => self.start_waiting(now),
            Acquire::Wait => {}
        }
        Ok(())
    }

    pub fn patch(&mut self, id: WidgetId, patch: WidgetPatch) {
        if let Some(host) = self.hosts.get_mut(&id) {
            let result = host.patch(patch);
            host.log(result);
        } else if let Some(pending) = self.creating.get_mut(&id) {
            if let Err(error) = pending.window.patch(patch) {
                tracing::warn!(%id, code = ?error.code(), "Could not patch pending web widget");
            }
        } else if let Some((req, _)) = self.waiting.iter_mut().find(|(req, _)| req.state.id == id) {
            patch_queued(&mut req.state, patch);
        }
    }

    pub fn destroy(&mut self, id: WidgetId, now: Instant) {
        self.waiting.retain(|(req, _)| req.state.id != id);
        if let Some(pending) = self.creating.get_mut(&id) {
            pending.cancelled = true;
        }
        if let Some(mut host) = self.hosts.remove(&id) {
            if self.hosts.is_empty() {
                host.retire();
                self.retained = Some(host);
            }
        }
        self.start_grace(now);
    }

    pub fn timer(&mut self, now: Instant) {
        self.poll_environment(now);
        self.poll_controllers(now);
        if self.phase != EnginePhaseMachine::Closing {
            self.tick_picker(now);
        }
        while let Some(event) = self.queue.pop() {
            match event {
                HostEvent::Page(id, event) => {
                    if let Some(host) = self.hosts.get_mut(&id) {
                        let result = host.page_event(&event, now);
                        host.log(result);
                        self.send(WebEvent::Page { id, event });
                    }
                }
                HostEvent::Toast(kind, message) => self.notice(kind, message),
            }
        }
        let failed: Vec<_> = self
            .hosts
            .iter_mut()
            .filter_map(|(&id, host)| {
                host.tick(now, self.click_through_shortcut)
                    .err()
                    .map(|error| (id, error))
            })
            .collect();
        for (id, error) in failed {
            self.destroy(id, now);
            self.create_failed(id, controller_error(error));
        }
        self.finish_clear();
        self.start_grace(now);
        match self.phase.tick(now) {
            Some(PhaseTimeout::Environment) => self.fail_environment(
                WebError::Engine("Environment creation timed out".into()),
                now,
            ),
            Some(PhaseTimeout::Teardown) => self.begin_teardown(now, false),
            Some(PhaseTimeout::Retry) => self.send(WebEvent::Engine(EngineView::Cold)),
            None => {}
        }
        if self.phase == EnginePhaseMachine::Closing {
            self.advance_teardown(now);
        } else {
            self.poll_periodic_checkpoint(now);
            self.observe_browser_exit();
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.phase
            .deadline()
            .into_iter()
            .chain(self.stage_deadline)
            .chain(self.quit_deadline)
            .chain(self.periodic_at)
            .chain(self.periodic_timeout)
            .chain(self.creating.values().map(|pending| pending.deadline))
            .chain(self.hosts.values().filter_map(WebWidgetHost::next_deadline))
            .chain(self.picker.deadline())
            .min()
    }

    fn fail_environment(&mut self, error: WebError, now: Instant) {
        self.phase.fail(now);
        self.send(WebEvent::Engine(EngineView::Failed {
            reason: error.to_string(),
        }));
        while let Some((request, _)) = self.waiting.pop_front() {
            self.create_failed(request.state.id, error.clone());
        }
        self.fail_pending_picker();
        self.environment_reply = None;
        self.exit_observer = None;
        self.environment = None;
        self.gfx = None;
        self.sta = None;
    }

    fn start_grace(&mut self, now: Instant) {
        let previous = self.state();
        self.phase.reconcile(
            now,
            self.leases.count(),
            Duration::from_millis(u64::from(self.config.idle_teardown_ms)),
        );
        self.post_phase(previous);
    }

    fn post_phase(&self, previous: WebEngineState) {
        let current = self.state();
        if previous == current {
            return;
        }
        let phase = match current {
            WebEngineState::Cold => EngineView::Cold,
            WebEngineState::Warming => EngineView::Warming,
            WebEngineState::Warm => EngineView::Warm,
            WebEngineState::Draining => EngineView::Draining,
            WebEngineState::Failed => return,
        };
        self.send(WebEvent::Engine(phase));
    }

    pub fn create_failed(&self, id: WidgetId, error: WebError) {
        tracing::warn!(%id, %error, "Could not create web widget");
        self.send(WebEvent::CreateFailed {
            id,
            error: WebErrorInfo {
                message: error.to_string(),
            },
        });
    }

    pub fn notice(&self, kind: ToastKind, message: NoticeText) {
        self.send(WebEvent::LocalizedNotice { kind, message });
    }

    pub fn send(&self, event: WebEvent) {
        self.sink.send(AppEvent::Web(event));
    }

    pub fn apply_geometry(
        &mut self,
        id: WidgetId,
        frame: pinlet_core::geometry::ScreenRect,
        commit: GeometryCommit,
    ) {
        if let Some(host) = self.hosts.get(&id) {
            host.log(host.apply_geometry(frame, commit));
        } else {
            self.patch(
                id,
                WidgetPatch {
                    frame: Some(frame),
                    ..WidgetPatch::default()
                },
            );
        }
    }
}

impl Drop for EngineCore {
    fn drop(&mut self) {
        self.drop_instances();
        self.exit_observer = None;
        self.environment = None;
        self.gfx = None;
        self.sta = None;
    }
}

pub(super) fn controller_error(error: Error) -> WebError {
    WebError::Controller(format!("WebView2 operation failed ({:?})", error.code()))
}

fn close_orphan(controller: &ICoreWebView2CompositionController) {
    if let Ok(controller) = controller.cast::<ICoreWebView2Controller>() {
        // SAFETY: A completion without an owner has no registrations and is on the creating STA.
        let _ = unsafe { controller.Close() };
    }
}

fn set_state_muted(state: &mut WidgetState, muted: bool) {
    state.is_muted = muted;
    if let pinlet_core::widget::WidgetMode::Live(pinlet_core::widget::LiveSource::WebClip(spec)) =
        &mut state.mode
    {
        spec.muted = muted;
    }
}

fn patch_queued(state: &mut WidgetState, patch: WidgetPatch) {
    if let Some(frame) = patch.frame {
        state.frame = frame;
    }
    if let Some(opacity) = patch.opacity {
        state.opacity = opacity;
    }
    if let Some(topmost) = patch.always_on_top {
        state.always_on_top = topmost;
    }
    if let Some(interaction) = patch.interaction {
        state.interaction = interaction;
    }
    if let Some(visible) = patch.visible {
        state.visible = visible;
    }
    if let Some(health) = patch.health {
        state.health = health;
    }
    if let Some(title) = patch.title {
        state.title = title;
    }
    if let Some(lock) = patch.lock_aspect {
        state.lock_aspect = lock;
    }
}
