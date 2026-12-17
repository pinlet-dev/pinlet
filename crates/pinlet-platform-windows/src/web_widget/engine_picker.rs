use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use pinlet_core::{
    config::{WebConfig, WidgetLauncherStyle},
    controller::WebEvent,
    web::picker::{HandoffToken, PickerOutcome},
};
use pinlet_platform::web::{WebCreate, WebError, WebPickRequest, WebRuntimeInfo};
use windows::{
    core::{Error, Result},
    Win32::Foundation::E_UNEXPECTED,
};

use super::{
    creation::request_controller, Acquire, ControllerReply, EngineCore, EnginePhaseMachine, Lease,
    CREATION_TIMEOUT,
};
use crate::web_widget::{
    host::WebWidgetHost,
    picker_compact_bar::{CompactBarAction, CompactSearchBar},
    picker_host::{PickerHost, PickerResult},
    web_picker_window::{PickerAction, PickerWindow},
};

const HANDOFF_WAIT: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct PickerSessions {
    pub compact_bar: Option<(CompactSearchBar, WebPickRequest)>,
    pub waiting: Option<(WebPickRequest, Lease)>,
    creating: Option<CreatingPicker>,
    active: Option<PickerHost>,
    handoff: Option<(HandoffToken, PickerHost, Instant)>,
    retained: Option<PickerHost>,
    next_token: u64,
}

struct CreatingPicker {
    request: WebPickRequest,
    lease: Lease,
    window: PickerWindow,
    reply: Rc<ControllerReply>,
    deadline: Instant,
}

impl PickerSessions {
    pub fn refresh_language(&self) -> Result<()> {
        if let Some((bar, _)) = &self.compact_bar {
            bar.refresh_placeholder();
        }
        if let Some(host) = &self.active {
            host.refresh_language()?;
        } else if let Some(pending) = &self.creating {
            pending.window.refresh_language()?;
        }
        Ok(())
    }

    pub fn is_active(&self) -> bool {
        self.compact_bar.is_some()
            || self.waiting.is_some()
            || self.creating.is_some()
            || self.active.is_some()
    }

    pub fn has_lease(&self) -> bool {
        self.waiting.is_some()
            || self.creating.is_some()
            || self.active.is_some()
            || self.handoff.is_some()
    }

    pub fn profile_host(&self) -> Option<&PickerHost> {
        self.active
            .as_ref()
            .or_else(|| self.handoff.as_ref().map(|(_, host, _)| host))
            .or(self.retained.as_ref())
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.creating
            .as_ref()
            .map(|pending| pending.deadline)
            .into_iter()
            .chain(self.active.as_ref().and_then(PickerHost::next_deadline))
            .chain(self.handoff.as_ref().map(|(_, _, at)| *at))
            .min()
    }

    pub fn drop_instances(&mut self) {
        self.compact_bar = None;
        if let Some(pending) = self.creating.take() {
            if let Some(Ok(controller)) = pending.reply.take() {
                super::close_orphan(&controller);
            }
        }
        self.active = None;
        self.handoff = None;
        self.retained = None;
    }

    pub fn take_handoff(&mut self, token: HandoffToken) -> Option<PickerHost> {
        if self
            .handoff
            .as_ref()
            .is_some_and(|(current, _, _)| *current == token)
        {
            return self.handoff.take().map(|(_, host, _)| host);
        }
        None
    }

    pub fn release_retired(&mut self) {
        self.retained = None;
    }
}

impl EngineCore {
    pub fn refresh_picker_language(&self) -> Result<()> {
        self.picker.refresh_language()
    }

    pub fn begin_picker(&mut self, mut req: WebPickRequest) -> std::result::Result<(), WebError> {
        if self.picker.is_active() || !req.web.enabled || self.quit_deadline.is_some() {
            return Err(WebError::Unsupported(
                "The web picker is unavailable".into(),
            ));
        }
        if !matches!(self.runtime_info(), WebRuntimeInfo::Available { .. }) {
            return Err(WebError::RuntimeMissing);
        }
        req.web = req.web.validated();
        if req.url.is_none() && req.launcher_style == WidgetLauncherStyle::CompactBar {
            let bar = CompactSearchBar::open(&req, Arc::clone(&self.sink))
                .map_err(|error| WebError::Platform(error.to_string()))?;
            self.picker.compact_bar = Some((bar, req));
            tracing::info!("Compact floating search bar opened");
            return Ok(());
        }
        self.begin_workbench_picker(req, Instant::now())
    }

    fn begin_workbench_picker(
        &mut self,
        req: WebPickRequest,
        now: Instant,
    ) -> std::result::Result<(), WebError> {
        let previous = self.state();
        let action = self
            .phase
            .acquire(now, self.leases.count(), req.web.max_widgets + 1)?;
        if self.phase != EnginePhaseMachine::Closing {
            self.config = req.web.clone();
        }
        self.picker.waiting = Some((req, self.leases.acquire()));
        self.post_phase(previous);
        match action {
            Acquire::Start => {
                if let Err(error) = self.start_environment() {
                    self.fail_environment(error, now);
                }
            }
            Acquire::Reuse => self.start_pending_picker(now),
            Acquire::Wait => {}
        }
        Ok(())
    }

    pub(super) fn start_pending_picker(&mut self, now: Instant) {
        let Some((request, lease)) = self.picker.waiting.take() else {
            return;
        };
        match self.create_picker_controller(&request) {
            Ok((window, reply)) => {
                self.picker.creating = Some(CreatingPicker {
                    request,
                    lease,
                    window,
                    reply,
                    deadline: now + CREATION_TIMEOUT,
                });
                tracing::info!("Web picker opened");
            }
            Err(error) => self.picker_failed(error),
        }
    }

    fn create_picker_controller(
        &self,
        req: &WebPickRequest,
    ) -> Result<(PickerWindow, Rc<ControllerReply>)> {
        let fail = || Error::from_hresult(E_UNEXPECTED);
        let gfx = self.gfx.as_ref().ok_or_else(fail)?;
        let env = self.environment.as_ref().ok_or_else(fail)?;
        let window = PickerWindow::create(req, Arc::clone(gfx), Arc::clone(&self.sink))?;
        let reply = request_controller(env, window.handle()?, &self.sink)?;
        Ok((window, reply))
    }

    pub fn cancel_picker(&mut self, now: Instant) {
        self.picker.compact_bar = None;
        self.picker.waiting = None;
        if let Some(pending) = self.picker.creating.take() {
            if let Some(Ok(controller)) = pending.reply.take() {
                super::close_orphan(&controller);
            }
        }
        let host = self
            .picker
            .active
            .take()
            .or_else(|| self.picker.handoff.take().map(|(_, host, _)| host));
        if let Some(host) = host {
            self.retire_picker(host);
        }
        self.start_grace(now);
    }

    pub(super) fn tick_picker(&mut self, now: Instant) {
        if let Some(action) = self
            .picker
            .compact_bar
            .as_mut()
            .and_then(|(bar, _)| bar.poll())
        {
            let Some((bar, mut req)) = self.picker.compact_bar.take() else {
                return;
            };
            drop(bar);
            match action {
                CompactBarAction::Cancel => {
                    self.complete_picker_cancel(now);
                    return;
                }
                CompactBarAction::Submit(url) => {
                    req.url = Some(url);
                    if let Err(error) = self.begin_workbench_picker(req, now) {
                        tracing::warn!(%error, "Could not expand compact bar into workbench");
                        self.send(WebEvent::PickerOutcome(PickerOutcome::Failed(
                            error.to_string(),
                        )));
                    }
                }
            }
        }
        if let Some(pending) = &self.picker.creating {
            let pending_action = pending.window.view.borrow().action.clone();
            if matches!(pending_action, Some(PickerAction::Cancel)) {
                self.complete_picker_cancel(now);
                return;
            }
            if matches!(pending_action, Some(PickerAction::ToggleAlwaysOnTop)) {
                pending.window.view.borrow_mut().action = None;
                let _ = pending.window.toggle_always_on_top();
            }
            let result = pending.reply.take().or_else(|| {
                (now >= pending.deadline).then(|| Err(Error::from_hresult(E_UNEXPECTED)))
            });
            if let Some(result) = result {
                let Some(pending) = self.picker.creating.take() else {
                    return;
                };
                match result.and_then(|composition| {
                    PickerHost::attach(
                        composition,
                        pending.window,
                        pending.lease,
                        pending.request,
                        Rc::clone(&self.queue),
                        Arc::clone(&self.sink),
                        now,
                    )
                }) {
                    Ok(host) => {
                        self.browser_pid = (host.browser_pid != 0)
                            .then_some(host.browser_pid)
                            .or(self.browser_pid);
                        self.picker.release_retired();
                        self.retained = None;
                        self.picker.active = Some(host);
                    }
                    Err(error) => self.picker_failed(error),
                }
            }
        }

        if let Some(host) = self.picker.active.as_mut() {
            match host.tick(now) {
                Ok(Some(PickerResult::Cancel)) => self.complete_picker_cancel(now),
                Ok(Some(PickerResult::Select(selection))) => {
                    let Some(host) = self.picker.active.take() else {
                        return;
                    };
                    host.hide();
                    let token = HandoffToken(self.picker.next_token.wrapping_add(1).max(1));
                    self.picker.next_token = token.0;
                    self.picker.handoff = Some((token, host, now + HANDOFF_WAIT));
                    self.send(WebEvent::PickerOutcome(PickerOutcome::Completed {
                        clip: selection.clip,
                        frame: selection.frame,
                        k0: selection.k0,
                        handoff: Some(token),
                        modifiers: selection.modifiers,
                    }));
                }
                Ok(None) => {}
                Err(error) => {
                    self.cancel_picker(now);
                    self.picker_failed(error);
                }
            }
        }
        if self
            .picker
            .handoff
            .as_ref()
            .is_some_and(|(_, _, at)| now >= *at)
        {
            if let Some((_, host, _)) = self.picker.handoff.take() {
                self.retire_picker(host);
            }
        }
    }

    fn complete_picker_cancel(&mut self, now: Instant) {
        self.cancel_picker(now);
        tracing::info!("Web picker cancelled");
        self.send(WebEvent::PickerOutcome(PickerOutcome::Cancelled));
    }

    fn picker_failed(&self, error: Error) {
        tracing::warn!(code = ?error.code(), "Web picker operation failed");
        self.send(WebEvent::PickerOutcome(PickerOutcome::Failed(
            "Could not open or read the web selection".into(),
        )));
    }

    fn retire_picker(&mut self, mut host: PickerHost) {
        host.retire();
        if self.hosts.is_empty() && self.retained.is_none() {
            self.picker.retained = Some(host);
        }
    }

    pub(super) fn try_handoff(&mut self, mut source: PickerHost, request: WebCreate) -> Result<()> {
        let gfx = self
            .gfx
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_UNEXPECTED))?;
        let window = super::WebWidgetWindow::create(
            request.state.clone(),
            Arc::clone(gfx),
            Arc::clone(&self.sink),
        )?;
        let lease = source
            .lease
            .take()
            .ok_or_else(|| Error::from_hresult(E_UNEXPECTED))?;
        let composition = source.reparent(window.handle()?)?;
        let id = request.state.id;
        let host = WebWidgetHost::attach(
            composition,
            window,
            lease,
            request,
            Rc::clone(&self.queue),
            Arc::clone(&self.sink),
            true,
        )?;
        let seq = self.next_activation_seq();
        host.window.view.borrow_mut().last_activated_seq = seq;
        self.hosts.insert(id, host);
        tracing::info!(%id, "Web picker handed off its controller");
        Ok(())
    }

    pub fn picker_is_active(&self) -> bool {
        self.picker.is_active()
    }

    pub fn update_web_config(&mut self, config: &WebConfig) {
        if !config.enabled {
            self.cancel_picker(Instant::now());
        }
        for host in self.hosts.values_mut() {
            host.update_input_config(config);
        }
        self.config = config.clone();
    }

    pub(super) fn fail_pending_picker(&mut self) {
        if self.picker.waiting.take().is_some() {
            self.send(WebEvent::PickerOutcome(PickerOutcome::Failed(
                "Could not start the web picker engine".into(),
            )));
        }
    }
}
