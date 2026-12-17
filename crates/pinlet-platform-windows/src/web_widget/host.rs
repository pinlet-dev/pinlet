#[path = "host_input.rs"]
mod input;

use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use pinlet_core::{
    controller::{AppEvent, PageEvent, WebEvent, WidgetEvent},
    geometry::ScreenRect,
    hotkey::HotkeySpec,
    web::{ClipStrategy, WebClipSpec},
    widget::{Interaction, WidgetId},
};
use pinlet_platform::{
    web::{GeometryCommit, NavAction, WebCreate},
    EventSink, WidgetPatch,
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, TrySuspendCompletedHandler};
use windows::core::{Error, Interface, Result};
use windows::Win32::Foundation::E_UNEXPECTED;

use super::{
    callbacks::{CallbackQueue, Reply},
    context_menu_web,
    cookies::CookieBridge,
    css_inject,
    host_events::{self, TokenBag},
    host_nav::{self, NavigationTarget},
    lease::Lease,
    phase::CREATION_TIMEOUT,
    preview::Preview,
    window::WebWidgetWindow,
    window_proc_interactive::{self, InteractiveInput},
};

const FIRST_SHOW: Duration = Duration::from_millis(1500);
const RETRY: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
];

pub(super) struct WebWidgetHost {
    tokens: TokenBag,
    controller: ClosingController,
    web: ICoreWebView2,
    controller3: ICoreWebView2Controller3,
    pub cookies: CookieBridge,
    script: Option<css_inject::Installation>,
    initial_cookies: Vec<pinlet_core::web::cookie::CookieRecord>,
    previews: Vec<(Instant, Preview)>,
    suspend_result: Option<Rc<Reply<Result<bool>>>>,
    pub(super) window: WebWidgetWindow,
    pub lease: Option<Lease>,
    _navigation: Rc<NavigationTarget>,
    allow_clipboard_read: bool,
    reused: bool,
    sink: Arc<dyn EventSink>,
    spec: WebClipSpec,
    started: Instant,
    show_at: Option<Instant>,
    reload_at: Option<Instant>,
    suspend_at: Option<Instant>,
    suspend_delay: Duration,
    reload_interval: Option<Duration>,
    retry: usize,
    shown: bool,
}

impl WebWidgetHost {
    pub fn attach(
        composition: ICoreWebView2CompositionController,
        window: WebWidgetWindow,
        lease: Lease,
        request: WebCreate,
        queue: Rc<CallbackQueue>,
        sink: Arc<dyn EventSink>,
        reused: bool,
    ) -> Result<Self> {
        let started = Instant::now();
        let mut spec = request
            .state
            .web_clip()
            .cloned()
            .ok_or_else(|| Error::from_hresult(E_UNEXPECTED))?;
        spec.strategy = ClipStrategy::VisualOffset;
        spec.muted = request.state.is_muted;
        let controller = ClosingController::new(composition.cast()?);
        let controller3: ICoreWebView2Controller3 = controller.controller.cast()?;
        // SAFETY: The new controller and compositions are on their creating STA.
        let web = unsafe {
            controller3.SetShouldDetectMonitorScaleChanges(false)?;
            controller3.SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RASTERIZATION_SCALE)?;
            controller.controller.SetZoomFactor(1.0)?;
            controller.controller.SetIsVisible(false)?;
            let background: ICoreWebView2Controller2 = controller.controller.cast()?;
            background.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                A: 0,
                R: 0,
                G: 0,
                B: 0,
            })?;
            controller.controller.CoreWebView2()?
        };
        configure_page(&web, spec.muted)?;
        let mut browser_pid = 0;
        // SAFETY: The live page exposes the owning browser PID through this writable field.
        unsafe { web.BrowserProcessId(&mut browser_pid) }?;
        let input = InteractiveInput::new(composition.clone(), browser_pid);
        let navigation = Rc::new(NavigationTarget {
            queue: Rc::clone(&queue),
            allow_clipboard_read: Cell::new(false),
        });
        let cookies = CookieBridge::new(&web)?;
        let reload_interval = spec
            .reload_every_s
            .map(|seconds| Duration::from_secs(u64::from(seconds)));
        let mut host = Self {
            tokens: TokenBag::default(),
            controller,
            controller3,
            web,
            cookies,
            window,
            lease: Some(lease),
            _navigation: navigation,
            allow_clipboard_read: request.web.allow_clipboard_read,
            reused,
            initial_cookies: request.cookies,
            previews: Vec::new(),
            script: None,
            suspend_result: None,
            sink,
            spec,
            started,
            show_at: None,
            reload_at: None,
            suspend_at: None,
            suspend_delay: Duration::from_secs(u64::from(request.web.suspend_hidden_after_s)),
            reload_interval,
            retry: 0,
            shown: false,
        };
        {
            let view = host.window.view.borrow();
            let visual = view
                .composition
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_UNEXPECTED))?;
            visual.attach(&composition)?;
        }
        host.apply_geometry(host.window.frame(), GeometryCommit::Final)?;
        let id = request.state.id;
        host_nav::install(
            &host.web,
            Some(id),
            Rc::downgrade(&host._navigation),
            &mut host.tokens,
        )?;
        host_events::install(&host.web, id, Rc::downgrade(&queue), &mut host.tokens)?;
        window_proc_interactive::install(
            &host.controller.controller,
            Rc::downgrade(&input),
            id,
            &host.sink,
            &mut host.tokens,
        )?;
        {
            let mut view = host.window.view.borrow_mut();
            view.glow.set_color(&request.web.glow_hex);
            view.input_channel = Some(input);
        }
        host.script = Some(css_inject::install(
            &host.web,
            &host.spec,
            host.window.view.borrow().geometry,
            &host.sink,
            reused,
        )?);
        Ok(host)
    }

    pub fn webview(&self) -> &ICoreWebView2 {
        &self.web
    }

    pub fn browser_pid(&self) -> Result<u32> {
        let mut pid = 0;
        // SAFETY: This property fills the writable PID field on the live STA webview.
        unsafe { self.web.BrowserProcessId(&mut pid) }?;
        Ok(pid)
    }

    pub fn patch(&mut self, patch: WidgetPatch) -> Result<()> {
        let visibility = patch.visible;
        self.window.patch(patch)?;
        if let Some(visible) = visibility {
            if visible {
                self.suspend_at = None;
                self.suspend_result = None;
                let page: ICoreWebView2_3 = self.web.cast()?;
                // SAFETY: The page belongs to the current STA and Resume is idempotent.
                unsafe { page.Resume() }?;
            } else if !self.suspend_delay.is_zero() {
                self.suspend_at = Some(Instant::now() + self.suspend_delay);
            }
            self.set_visible(self.shown && visible)?;
        }
        Ok(())
    }

    pub fn apply_geometry(&self, frame: ScreenRect, commit: GeometryCommit) -> Result<()> {
        self.window.place(frame)?;
        let mut view = self.window.view.borrow_mut();
        if commit == GeometryCommit::Final {
            view.final_drag = false;
            let geometry = pinlet_core::web::portal::compute_locked_visual(
                view.viewport,
                view.region,
                frame.size(),
                view.committed_k,
            );
            if geometry == view.geometry
                && geometry.render_k == view.committed_k
                && self.shown
                && view.viewport_is_applied(&geometry)
            {
                // SAFETY: Parent movement may change browser placement and is reported on this STA.
                return unsafe {
                    self.controller
                        .controller
                        .NotifyParentWindowPositionChanged()
                };
            }
        }
        view.update_geometry(Some(&self.controller3), frame, commit)?;
        if commit == GeometryCommit::Final {
            // SAFETY: Geometry changes are complete and the controller's parent is live.
            unsafe {
                self.controller
                    .controller
                    .NotifyParentWindowPositionChanged()
            }?;
        }
        Ok(())
    }

    pub fn set_muted(&mut self, muted: bool) -> Result<()> {
        let web: ICoreWebView2_8 = self.web.cast()?;
        // SAFETY: This is a live controller on its originating STA.
        unsafe { web.SetIsMuted(muted) }?;
        self.spec.muted = muted;
        self.window.view.borrow_mut().state.is_muted = muted;
        if !muted {
            host_nav::wake_page_audio(&self.web)?;
        }
        Ok(())
    }

    pub fn navigate(&mut self, action: NavAction) -> Result<()> {
        host_nav::navigate(&self.web, action)
    }

    pub fn refresh_cookies(
        &mut self,
        cookies: Vec<pinlet_core::web::cookie::CookieRecord>,
        policy: pinlet_core::web::CookiePolicy,
    ) {
        let (applied, rejected) = self.cookies.apply(
            cookies,
            &self.spec.url,
            self.spec.cookie_policy.restricted_by(policy),
        );
        self.report_cookies(applied, rejected);
        if applied > 0 && host_nav::current_host_matches(&self.web, &self.spec.url) {
            let result = self.navigate(NavAction::Reload);
            self.log(result);
        }
    }

    fn report_cookies(&self, applied: u32, rejected: u32) {
        if applied != 0 || rejected != 0 {
            tracing::debug!(id = %self.id(), applied, rejected, "Web cookie application");
            self.send(WebEvent::CookiesApplied {
                id: self.id(),
                applied,
                rejected,
            });
        }
    }

    pub fn retire(&mut self) {
        self.lease.take();
        self.previews.clear();
        self.suspend_result = None;
        self.log(self.set_visible(false));
    }

    pub fn page_event(&mut self, event: &PageEvent, now: Instant) -> Result<()> {
        match event {
            PageEvent::NavDone | PageEvent::NavFailed { .. } => {
                let zoom = self.window.view.borrow().zoom_factor();
                // SAFETY: Reassert the current portal zoom on the controller's owning STA.
                unsafe { self.controller.controller.SetZoomFactor(zoom) }?;
                self.window.view.borrow_mut().loading = false;
                self.window.view.borrow_mut().redraw()?;
                self.show_first()?;
                if *event == PageEvent::NavDone {
                    self.retry = 0;
                    self.reload_at = self.reload_interval.map(|interval| now + interval);
                }
            }
            PageEvent::Crashed | PageEvent::ProcessFailed { .. } => self.retry_later(now),
            PageEvent::Title(_) | PageEvent::NavStarted => {}
        }
        Ok(())
    }

    pub fn capture_preview(&mut self, request_id: u64) -> Result<()> {
        self.apply_geometry(self.window.frame(), GeometryCommit::Final)?;
        let preview = Preview::start(
            &self.web,
            request_id,
            self.window.view.borrow().geometry.bounds,
            &self.sink,
        )?;
        self.previews
            .push((Instant::now() + CREATION_TIMEOUT, preview));
        Ok(())
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.show_at
            .into_iter()
            .chain(self.reload_at)
            .chain(self.suspend_at)
            .chain(
                self.script
                    .as_ref()
                    .map(|_| self.started + CREATION_TIMEOUT),
            )
            .chain(self.previews.iter().map(|(deadline, _)| *deadline))
            .chain(self.mode_deadline())
            .min()
    }

    pub fn tick(&mut self, now: Instant, _shortcut: Option<HotkeySpec>) -> Result<()> {
        if let Some(script) = &mut self.script {
            if script.ready()? {
                self.script = None;
                let (applied, rejected) = self.cookies.apply(
                    std::mem::take(&mut self.initial_cookies),
                    &self.spec.url,
                    self.spec.cookie_policy,
                );
                self.report_cookies(applied, rejected);
                if self.reused {
                    self.page_event(&PageEvent::NavDone, now)?;
                } else {
                    self.navigate(NavAction::Go(self.spec.url.clone()))?;
                    self.show_at = Some(now + FIRST_SHOW);
                }
            } else if now >= self.started + CREATION_TIMEOUT {
                return Err(Error::from_hresult(E_UNEXPECTED));
            }
        }
        if self.show_at.is_some_and(|at| at <= now) {
            self.show_first()?;
        }
        if self.reload_at.is_some_and(|at| at <= now) {
            if self.navigate(NavAction::Reload).is_ok() {
                self.reload_at = self.reload_interval.map(|interval| now + interval);
            } else {
                self.retry_later(now);
            }
        }
        if self.suspend_at.is_some_and(|at| at <= now) {
            self.suspend_at = None;
            match self.try_suspend() {
                Ok(reply) => self.suspend_result = Some(reply),
                Err(error) => self.log(Err(error)),
            }
        }
        if self
            .suspend_result
            .as_ref()
            .is_some_and(|result| result.take().is_some())
        {
            self.suspend_result = None;
        }
        let id = self.id();
        let sink = &self.sink;
        self.previews.retain(|(deadline, preview)| {
            let result = preview
                .poll()
                .or_else(|| (*deadline <= now).then(|| Err("Web preview timed out".into())));
            if let Some(result) = result {
                sink.send(AppEvent::Web(WebEvent::Preview {
                    request_id: preview.request_id,
                    result,
                }));
                false
            } else {
                true
            }
        });
        let final_drag = self.window.view.borrow().final_drag;
        if final_drag {
            self.log(self.apply_geometry(self.window.frame(), GeometryCommit::Final));
        }
        self.tick_mode(now)?;
        let menu = {
            let mut view = self.window.view.borrow_mut();
            view.context_anchor.take().map(|anchor| {
                (
                    anchor,
                    view.state.interaction == Interaction::Locked,
                    view.state.always_on_top,
                )
            })
        };
        if let Some((anchor, locked, always_on_top)) = menu {
            match context_menu_web::choose(
                self.window.handle()?,
                anchor,
                locked,
                self.mode() == pinlet_core::web::input_mode::WebInputMode::Interactive,
                self.spec.muted,
                always_on_top,
            ) {
                Ok(Some(action)) => self.sink.send(AppEvent::Widget {
                    id,
                    event: WidgetEvent::ContextAction(action),
                }),
                Ok(None) => {}
                Err(error) => self.log(Err(error)),
            }
        }
        Ok(())
    }

    pub fn log(&self, result: Result<()>) {
        if let Err(error) = result {
            tracing::warn!(id = %self.id(), code = ?error.code(), "Web widget operation failed");
        }
    }

    fn id(&self) -> WidgetId {
        self.window.view.borrow().state.id
    }

    fn retry_later(&mut self, now: Instant) {
        self.reload_at = Some(now + RETRY[self.retry]);
        self.retry = (self.retry + 1).min(RETRY.len() - 1);
    }

    fn show_first(&mut self) -> Result<()> {
        if self.shown {
            return Ok(());
        }
        self.show_at = None;
        let visible = self.window.view.borrow().state.visible;
        self.set_visible(visible)?;
        self.shown = true;
        self.send(WebEvent::Created { id: self.id() });
        tracing::info!(id = %self.id(), controller_ms = self.started.elapsed().as_millis(), "Web widget shown");
        Ok(())
    }

    fn set_visible(&self, visible: bool) -> Result<()> {
        // SAFETY: The visibility property is set on this live controller's native thread.
        unsafe { self.controller.controller.SetIsVisible(visible) }?;
        self.window.show(visible)
    }

    fn try_suspend(&self) -> Result<Rc<Reply<Result<bool>>>> {
        let page: ICoreWebView2_3 = self.web.cast()?;
        let reply = Reply::new(&self.sink);
        let weak = Rc::downgrade(&reply);
        let handler = TrySuspendCompletedHandler::create(Box::new(move |status, suspended| {
            if let Some(reply) = weak.upgrade() {
                reply.complete(status.map(|()| suspended));
            }
            Ok(())
        }));
        // SAFETY: The page is hidden and the callback is retained by WebView2 until invoked.
        unsafe { page.TrySuspend(&handler) }?;
        Ok(reply)
    }

    fn send(&self, event: WebEvent) {
        self.sink.send(AppEvent::Web(event));
    }
}

impl Drop for WebWidgetHost {
    fn drop(&mut self) {
        self.tokens.clear();
        let input = self.window.view.borrow_mut().input_channel.take();
        if let (Some(input), Ok(hwnd)) = (input, self.window.handle()) {
            input.forward.release(hwnd);
        }
        self.controller.close();
    }
}

pub(super) struct ClosingController {
    pub controller: ICoreWebView2Controller,
    closed: bool,
}

impl ClosingController {
    pub fn new(controller: ICoreWebView2Controller) -> Self {
        Self {
            controller,
            closed: false,
        }
    }

    pub fn disarm(&mut self) {
        self.closed = true;
    }

    pub fn close(&mut self) {
        if !std::mem::replace(&mut self.closed, true) {
            // SAFETY: Every call closes this controller at most once and on its owning STA.
            let _ = unsafe { self.controller.Close() };
        }
    }
}

impl Drop for ClosingController {
    fn drop(&mut self) {
        self.close();
    }
}

pub(super) fn configure_page(web: &ICoreWebView2, muted: bool) -> Result<()> {
    // SAFETY: All interface queries and settings apply to this live WebView2 STA.
    unsafe {
        let settings = web.Settings()?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetAreDevToolsEnabled(cfg!(debug_assertions))?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetIsBuiltInErrorPageEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsWebMessageEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        if let Ok(settings2) = settings.cast::<ICoreWebView2Settings2>() {
            if let Ok(ua) =
                crate::win_util::wstr::to_wide_nul(super::env_options::DESKTOP_USER_AGENT)
            {
                let _ = settings2.SetUserAgent(windows::core::PCWSTR(ua.as_ptr()));
            }
        }
        settings
            .cast::<ICoreWebView2Settings3>()?
            .SetAreBrowserAcceleratorKeysEnabled(false)?;
        let autofill = settings.cast::<ICoreWebView2Settings4>()?;
        autofill.SetIsGeneralAutofillEnabled(false)?;
        autofill.SetIsPasswordAutosaveEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings5>()?
            .SetIsPinchZoomEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings6>()?
            .SetIsSwipeNavigationEnabled(false)?;
        web.cast::<ICoreWebView2_8>()?.SetIsMuted(muted)
    }
}
