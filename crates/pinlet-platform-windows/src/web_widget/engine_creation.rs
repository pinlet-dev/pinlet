use std::{rc::Rc, sync::Arc, time::Instant};

use crate::{
    gfx::GfxDevice,
    web_widget::env_options::build_env_spec,
    win_util::{raii::ComScope, wstr::to_wide_nul},
};
use pinlet_core::controller::{EngineView, WebEvent};
use pinlet_platform::web::{WebCreate, WebError};
use webview2_com::{
    CreateCoreWebView2CompositionControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, Microsoft::Web::WebView2::Win32::*,
};
use windows::{
    core::{Error, Interface, Result, PCWSTR},
    Win32::{
        Foundation::{E_POINTER, HWND},
        System::Com::COINIT_APARTMENTTHREADED,
    },
};

use super::{
    close_orphan, controller_error, profile, ControllerReply, EngineCore, ExitObserver, Lease,
    Pending, Reply, WebWidgetHost, WebWidgetWindow, CREATION_TIMEOUT,
};

impl EngineCore {
    pub(super) fn start_environment(&mut self) -> std::result::Result<(), WebError> {
        self.sta = Some(
            ComScope::initialize(COINIT_APARTMENTTHREADED).map_err(profile::environment_error)?,
        );
        let spec = build_env_spec(&self.paths, &self.config);
        profile::prepare(&spec.user_data_dir).map_err(|error| {
            WebError::Engine(format!(
                "Could not open the web profile ({:?})",
                error.kind()
            ))
        })?;
        self.check_profile_size(spec.user_data_dir.clone());
        let path = to_wide_nul(&spec.user_data_dir).map_err(profile::environment_error)?;
        let options = spec.options().map_err(profile::environment_error)?;
        let reply = Reply::new(&self.sink);
        let weak = Rc::downgrade(&reply);
        let handler =
            CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
                if let Some(reply) = weak.upgrade() {
                    reply.complete(
                        status.and_then(|()| env.ok_or_else(|| Error::from_hresult(E_POINTER))),
                    );
                }
                Ok(())
            }));
        // SAFETY: The path/options remain valid for the call and WebView2 retains the handler for completion.
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                PCWSTR(path.as_ptr()),
                &options,
                &handler,
            )
        }
        .map_err(profile::environment_error)?;
        self.environment_reply = Some(reply);
        tracing::info!("Web environment requested");
        Ok(())
    }

    pub(super) fn poll_environment(&mut self, now: Instant) {
        let Some(result) = self
            .environment_reply
            .as_ref()
            .and_then(|reply| reply.take())
        else {
            return;
        };
        self.environment_reply = None;
        let ready = result.and_then(|environment| {
            let observer = ExitObserver::arm(&environment, &self.sink)?;
            let gfx = GfxDevice::acquire()?;
            self.environment = Some(environment);
            self.exit_observer = Some(observer);
            self.gfx = Some(gfx);
            Ok(())
        });
        match ready {
            Ok(()) => {
                self.phase.environment_ready();
                self.send(WebEvent::Engine(EngineView::Warm));
                self.schedule_periodic(now);
                self.start_waiting(now);
            }
            Err(error) => self.fail_environment(profile::environment_error(error), now),
        }
    }

    pub(super) fn start_waiting(&mut self, now: Instant) {
        while let Some((request, lease)) = self.waiting.pop_front() {
            let id = request.state.id;
            if let Err(error) = self.start_controller(request, lease, now) {
                self.create_failed(id, controller_error(error));
            }
        }
        self.start_pending_picker(now);
        self.start_grace(now);
    }

    fn start_controller(&mut self, request: WebCreate, lease: Lease, now: Instant) -> Result<()> {
        let env = self
            .environment
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let gfx = self
            .gfx
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let window = WebWidgetWindow::create(
            request.state.clone(),
            Arc::clone(gfx),
            Arc::clone(&self.sink),
        )?;
        let reply = request_controller(env, window.handle()?, &self.sink)?;
        self.creating.insert(
            request.state.id,
            Pending {
                request,
                lease,
                window,
                reply,
                deadline: now + CREATION_TIMEOUT,
                cancelled: false,
            },
        );
        Ok(())
    }

    pub(super) fn poll_controllers(&mut self, now: Instant) {
        let ready: Vec<_> = self
            .creating
            .iter()
            .filter_map(|(&id, pending)| {
                pending
                    .reply
                    .take()
                    .or_else(|| {
                        (pending.deadline <= now).then(|| Err(Error::from_hresult(E_POINTER)))
                    })
                    .map(|result| (id, result))
            })
            .collect();
        for (id, result) in ready {
            let Some(pending) = self.creating.remove(&id) else {
                continue;
            };
            if pending.cancelled {
                if let Ok(controller) = result {
                    close_orphan(&controller);
                }
                continue;
            }
            let attached = result.and_then(|controller| {
                WebWidgetHost::attach(
                    controller,
                    pending.window,
                    pending.lease,
                    pending.request,
                    Rc::clone(&self.queue),
                    Arc::clone(&self.sink),
                    false,
                )
            });
            match attached {
                Ok(host) => {
                    let seq = self.next_activation_seq();
                    host.window.view.borrow_mut().last_activated_seq = seq;
                    self.browser_pid = host
                        .browser_pid()
                        .ok()
                        .filter(|pid| *pid != 0)
                        .or(self.browser_pid);
                    tracing::info!(%id, pid = ?self.browser_pid, "Web controller attached");
                    self.hosts.insert(id, host);
                    self.retained = None;
                    self.picker.release_retired();
                }
                Err(error) => self.create_failed(id, controller_error(error)),
            }
        }
    }
}

pub(super) fn request_controller(
    env: &ICoreWebView2Environment,
    hwnd: HWND,
    sink: &Arc<dyn pinlet_platform::EventSink>,
) -> Result<Rc<ControllerReply>> {
    let env: ICoreWebView2Environment3 = env.cast()?;
    let reply = Reply::new(sink);
    let weak = Rc::downgrade(&reply);
    let handler = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(
        move |status, controller| {
            if let Some(reply) = weak.upgrade() {
                reply.complete(
                    status.and_then(|()| controller.ok_or_else(|| Error::from_hresult(E_POINTER))),
                );
            } else if let Some(controller) = controller {
                close_orphan(&controller);
            }
            Ok(())
        },
    ));
    // SAFETY: The pending request owns the parent HWND and COM retains the callback on this STA.
    unsafe { env.CreateCoreWebView2CompositionController(hwnd, &handler) }?;
    Ok(reply)
}
