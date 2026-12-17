use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use pinlet_core::{
    controller::{EngineView, ToastKind, WebEvent},
    i18n::NoticeText,
};
use pinlet_platform::web::{ClearScope, WebEngineState};

use crate::runtime::memtrim;

use super::{
    profile::{self, ClearPlan},
    Acquire, EngineCore, EnginePhaseMachine, TeardownStep,
};
use crate::web_widget::{
    session_cookies::SessionCookiePromoter,
    teardown::{plan_teardown, CHECKPOINT_LIMIT, QUIT_LIMIT},
};

impl EngineCore {
    pub fn shutdown(&mut self, now: Instant) {
        if self.quit_deadline.is_some() || self.state() == WebEngineState::Cold {
            return;
        }
        self.begin_teardown(now, true);
        self.advance_teardown(now);
    }

    pub(super) fn begin_teardown(&mut self, now: Instant, quit: bool) {
        if quit {
            self.quit_deadline = Some(now + QUIT_LIMIT);
            self.waiting.clear();
            self.picker.waiting = None;
        }
        let previous = self.state();
        self.phase.shutdown();
        self.post_phase(previous);
        self.periodic_at = None;
        self.periodic_timeout = None;
        self.clear_reply = None;
        if self.steps.is_empty() {
            self.steps = plan_teardown(quit, self.config.session_cookie_ttl_days).into();
            self.stage_deadline = None;
        }
    }

    pub(super) fn advance_teardown(&mut self, now: Instant) {
        self.observe_browser_exit();
        while let Some(&step) = self.steps.front() {
            if matches!(
                step,
                TeardownStep::Checkpoint(_) | TeardownStep::AwaitExit(_)
            ) && self.quit_deadline.is_some_and(|deadline| now >= deadline)
            {
                self.checkpoint = None;
                self.complete_step();
                continue;
            }
            match step {
                TeardownStep::Checkpoint(limit) => {
                    if self.stage_deadline.is_none() {
                        if self.checkpoint.is_none() {
                            self.start_checkpoint();
                        }
                        self.stage_deadline = Some(now + limit);
                    }
                    if !self.poll_checkpoint(self.stage_deadline, now) {
                        return;
                    }
                }
                TeardownStep::DropHosts => self.drop_instances(),
                TeardownStep::AwaitExit(limit) => {
                    if let Some(pid) = self.browser_pid {
                        let until = *self.stage_deadline.get_or_insert(now + limit);
                        if now < until {
                            return;
                        }
                        tracing::warn!(pid, "Timed out waiting for BrowserProcessExited");
                    }
                }
                TeardownStep::DropEnvironment => {
                    self.exit_observer = None;
                    self.environment = None;
                    self.environment_reply = None;
                    self.browser_pid = None;
                }
                TeardownStep::DropGraphics => {
                    self.gfx = None;
                    self.sta = None;
                }
                TeardownStep::Trim => {
                    if let Err(error) = memtrim::trim() {
                        tracing::warn!(code = ?error.code(), "Could not trim the web engine working set");
                    }
                }
                TeardownStep::SetCold => {
                    self.phase = EnginePhaseMachine::Cold;
                    self.quit_deadline = None;
                    self.send(WebEvent::Engine(EngineView::Cold));
                    tracing::info!("Web engine cold");
                }
            }
            self.complete_step();
        }
        let queued = self
            .waiting
            .front()
            .map(|(request, _)| &request.web)
            .or_else(|| {
                self.picker
                    .waiting
                    .as_ref()
                    .map(|(request, _)| &request.web)
            });
        if let Some(config) = queued {
            self.config = config.clone();
            if matches!(
                self.phase.acquire(now, 0, self.config.max_widgets),
                Ok(Acquire::Start)
            ) {
                self.send(WebEvent::Engine(EngineView::Warming));
                if let Err(error) = self.start_environment() {
                    self.fail_environment(error, now);
                }
            }
        }
    }

    pub(super) fn drop_instances(&mut self) {
        self.checkpoint = None;
        self.hosts.clear();
        self.retained = None;
        self.picker.drop_instances();
        for (_, pending) in self.creating.drain() {
            if let Some(Ok(controller)) = pending.reply.take() {
                super::close_orphan(&controller);
            }
        }
    }

    fn complete_step(&mut self) {
        self.steps.pop_front();
        self.stage_deadline = None;
    }

    pub(super) fn observe_browser_exit(&mut self) {
        if let Some(pid) = self
            .exit_observer
            .as_ref()
            .and_then(|observer| observer.take_exit())
        {
            tracing::info!(pid, "BrowserProcessExited");
            if self.browser_pid == Some(pid) {
                self.browser_pid = None;
            }
        }
    }

    fn start_checkpoint(&mut self) {
        if self.config.session_cookie_ttl_days == 0 || self.saved_hosts.is_empty() {
            return;
        }
        let cookies = self
            .hosts
            .values()
            .next()
            .or(self.retained.as_ref())
            .map(|host| &host.cookies)
            .or_else(|| self.picker.profile_host().map(|host| &host.cookies));
        let Some(cookies) = cookies else {
            return;
        };
        let promoter = SessionCookiePromoter {
            allow_hosts: self.saved_hosts.clone(),
            ttl_days: self.config.session_cookie_ttl_days,
        };
        match promoter.run(&cookies.manager, &self.sink) {
            Ok(checkpoint) => self.checkpoint = Some(checkpoint),
            Err(error) => {
                tracing::warn!(code = ?error.code(), "Could not start web cookie checkpoint")
            }
        }
    }

    fn poll_checkpoint(&mut self, deadline: Option<Instant>, now: Instant) -> bool {
        let Some(checkpoint) = &self.checkpoint else {
            return true;
        };
        if let Some(result) = checkpoint.poll() {
            self.checkpoint = None;
            match result {
                Ok(promoted) => tracing::info!(promoted, "Web cookie checkpoint complete"),
                Err(error) => tracing::warn!(code = ?error.code(), "Web cookie checkpoint failed"),
            }
            true
        } else if deadline.is_some_and(|deadline| now >= deadline) {
            self.checkpoint = None;
            tracing::warn!("Web cookie checkpoint timed out");
            true
        } else {
            false
        }
    }

    pub(super) fn schedule_periodic(&mut self, now: Instant) {
        let minutes = self.config.cookie_checkpoint_min;
        self.periodic_at = (minutes != 0 && self.config.session_cookie_ttl_days != 0)
            .then(|| now + Duration::from_secs(u64::from(minutes) * 60));
    }

    pub(super) fn poll_periodic_checkpoint(&mut self, now: Instant) {
        if self.periodic_at.is_some_and(|at| at <= now) {
            if self.state() == WebEngineState::Warm {
                self.start_checkpoint();
                self.periodic_timeout = self.checkpoint.as_ref().map(|_| now + CHECKPOINT_LIMIT);
            }
            self.schedule_periodic(now);
        }
        if self.poll_checkpoint(self.periodic_timeout, now) {
            self.periodic_timeout = None;
        }
    }

    pub(super) fn check_profile_size(&self, path: std::path::PathBuf) {
        let sink = Arc::downgrade(&self.sink);
        let limit = self.config.profile_max_mb;
        let _ = std::thread::Builder::new()
            .name("pinlet-web-profile".into())
            .spawn(move || {
                if profile::exceeds_limit(&path, limit).unwrap_or(false) {
                    if let Some(sink) = sink.upgrade() {
                        sink.send(pinlet_core::controller::AppEvent::Web(
                            WebEvent::LocalizedNotice {
                                kind: ToastKind::Warn,
                                message: NoticeText::WebProfileLarge,
                            },
                        ));
                    }
                }
            });
    }

    pub fn clear_data(&mut self, scope: ClearScope) {
        let host = self.hosts.values().next().or(self.retained.as_ref());
        let plan = profile::plan_clear(
            &self.paths.web_profile_dir,
            scope,
            host.is_some() && self.phase != EnginePhaseMachine::Closing,
            self.phase == EnginePhaseMachine::Cold,
        );
        match plan {
            ClearPlan::ActiveProfile => {
                if let Some(host) = host.filter(|_| self.clear_reply.is_none()) {
                    match profile::clear_profile(host.webview(), &self.sink) {
                        Ok(reply) => self.clear_reply = Some(reply),
                        Err(_) => self.notice(ToastKind::Warn, NoticeText::ClearProfileFailed),
                    }
                }
            }
            ClearPlan::ActiveSite(hostname) => {
                if let Some(host) = host {
                    if profile::clear_site(&host.cookies, &hostname).is_err() {
                        self.notice(ToastKind::Warn, NoticeText::ClearCookiesFailed);
                    }
                }
            }
            ClearPlan::ColdProfile(path) => {
                if profile::remove_cold_profile(&path).is_err() {
                    self.notice(ToastKind::Warn, NoticeText::ClearProfileFailed);
                }
            }
            ClearPlan::Unavailable => self.notice(ToastKind::Warn, NoticeText::WebDataUnavailable),
        }
    }

    pub(super) fn finish_clear(&mut self) {
        if let Some(result) = self.clear_reply.as_ref().and_then(|reply| reply.take()) {
            self.clear_reply = None;
            if result.is_err() {
                self.notice(ToastKind::Warn, NoticeText::ClearProfileFailed);
            }
        }
    }
}
