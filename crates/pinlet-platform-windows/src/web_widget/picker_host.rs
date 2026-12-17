use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use pinlet_core::{
    controller::{AppEvent, WebEvent},
    geometry::ScreenRect,
    hotkey::Modifiers,
    web::{
        resolve_launcher_input, ClipOrigin, ClipStrategy, CookiePolicy, CssPoint, ScrollbarPolicy,
        SourceViewport, UserAgentKind, WebClipSpec, WebUrl,
    },
};
use pinlet_platform::{
    web::{NavAction, WebPickRequest},
    EventSink,
};
use serde_json::Value;
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, ExecuteScriptCompletedHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler, SourceChangedEventHandler,
    WebMessageReceivedEventHandler,
};
use windows::{
    core::{w, Error, Interface, Result, PCWSTR, PWSTR},
    Win32::Foundation::{E_INVALIDARG, E_UNEXPECTED, HWND, RECT},
};

use super::{
    callbacks::{CallbackQueue, Reply},
    cookies::CookieBridge,
    focus,
    host::{configure_page, ClosingController},
    host_events::TokenBag,
    host_nav::{self, NavigationTarget},
    lease::Lease,
    picker_start_page,
    web_picker_window::{PickerAction, PickerWindow},
    window_proc_interactive::{InteractiveInput, KeyAction},
};
use crate::win_util::wstr::to_wide_nul;

const NAV_WAIT: Duration = Duration::from_secs(8);
const START_PAGE_LOAD_WAIT: Duration = Duration::from_secs(3);
const START_PAGE_RETRY_WAIT: Duration = Duration::from_millis(280);
const START_PAGE_MAX_RETRIES: u8 = 3;
const METRICS_WAIT: Duration = Duration::from_secs(2);
const METRICS: windows::core::PCWSTR = w!("({width:innerWidth,height:innerHeight,client:document.documentElement.clientWidth,x:scrollX,y:scrollY,dpr:devicePixelRatio,url:location.href,title:document.title})");

pub(super) struct PickerSelection {
    pub clip: Box<WebClipSpec>,
    pub frame: ScreenRect,
    pub k0: f32,
    pub modifiers: Modifiers,
}

pub(super) enum PickerResult {
    Cancel,
    Select(PickerSelection),
}

struct PickerCallbacks {
    loaded: Cell<bool>,
    source_changed: Cell<bool>,
    start_page_ready: Cell<bool>,
    action: RefCell<Option<PickerAction>>,
    input: Rc<InteractiveInput>,
    sink: Arc<dyn EventSink>,
}

impl PickerCallbacks {
    fn wake(&self) {
        self.sink.send(AppEvent::Web(WebEvent::PlatformWork));
    }
}

struct ReadingMetrics {
    reply: Rc<Reply<Result<String>>>,
    rect: ScreenRect,
    modifiers: Modifiers,
    deadline: Instant,
}

pub(super) struct PickerHost {
    tokens: TokenBag,
    controller: ClosingController,
    composition: ICoreWebView2CompositionController,
    pub web: ICoreWebView2,
    pub cookies: CookieBridge,
    pub window: PickerWindow,
    pub lease: Option<Lease>,
    callbacks: Rc<PickerCallbacks>,
    _navigation: Rc<NavigationTarget>,
    load_at: Option<Instant>,
    on_start_page: bool,
    start_page_ready: bool,
    start_page_retry_at: Option<Instant>,
    start_page_retries: u8,
    metrics: Option<ReadingMetrics>,
    pub browser_pid: u32,
}

impl PickerHost {
    pub fn attach(
        composition: ICoreWebView2CompositionController,
        window: PickerWindow,
        lease: Lease,
        request: WebPickRequest,
        queue: Rc<CallbackQueue>,
        sink: Arc<dyn EventSink>,
        now: Instant,
    ) -> Result<Self> {
        let controller = ClosingController::new(composition.cast()?);
        let controller3: ICoreWebView2Controller3 = controller.controller.cast()?;
        let geometry = window.view.borrow().geometry;
        let (width, height) = geometry.viewport_css();
        let top = (geometry.toolbar_h as f32 / geometry.monitor_scale).round() as i32;
        let mut browser_pid = 0;
        // SAFETY: The controller is being initialized on the STA that owns the picker.
        let web = unsafe {
            if let Ok(background) = controller.controller.cast::<ICoreWebView2Controller2>() {
                let _ = background.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                    A: 255,
                    R: 24,
                    G: 25,
                    B: 28,
                });
            }
            controller3.SetShouldDetectMonitorScaleChanges(false)?;
            controller3.SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RASTERIZATION_SCALE)?;
            controller3.SetRasterizationScale(f64::from(geometry.monitor_scale))?;
            controller.controller.SetBounds(RECT {
                left: 0,
                top,
                right: width as i32,
                bottom: top + height as i32,
            })?;
            controller.controller.SetZoomFactor(1.0)?;
            let web = controller.controller.CoreWebView2()?;
            web.BrowserProcessId(&mut browser_pid)?;
            web
        };
        configure_page(&web, request.is_muted)?;
        let initial_url = request.url;
        let on_start_page = initial_url.is_none();
        if on_start_page {
            // SAFETY: Enables postMessage strictly for our local start page until a real URL loads.
            unsafe {
                web.Settings()?.SetIsWebMessageEnabled(true)?;
            }
        }
        let input = InteractiveInput::new(composition.clone(), browser_pid);
        let callbacks = Rc::new(PickerCallbacks {
            loaded: Cell::new(false),
            source_changed: Cell::new(false),
            start_page_ready: Cell::new(false),
            action: RefCell::new(None),
            input,
            sink,
        });
        let navigation = Rc::new(NavigationTarget {
            queue,
            allow_clipboard_read: Cell::new(request.web.allow_clipboard_read),
        });
        let cookies = CookieBridge::new(&web)?;
        let mut host = Self {
            tokens: TokenBag::default(),
            controller,
            composition,
            web,
            cookies,
            window,
            lease: Some(lease),
            callbacks,
            _navigation: navigation,
            load_at: Some(
                now + if on_start_page {
                    START_PAGE_LOAD_WAIT
                } else {
                    NAV_WAIT
                },
            ),
            on_start_page,
            start_page_ready: !on_start_page,
            start_page_retry_at: on_start_page.then(|| now + START_PAGE_RETRY_WAIT),
            start_page_retries: 0,
            metrics: None,
            browser_pid,
        };
        {
            let mut view = host.window.view.borrow_mut();
            let visual = view
                .composition
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_UNEXPECTED))?;
            visual.attach(&host.composition)?;
            visual.commit()?;
            view.input = Some(Rc::clone(&host.callbacks.input));
        }
        // SAFETY: Show the composition controller and sync parent bounds only after visual commit.
        unsafe {
            host.controller.controller.SetIsVisible(true)?;
            host.controller
                .controller
                .NotifyParentWindowPositionChanged()?;
        }
        host_nav::install(
            &host.web,
            None,
            Rc::downgrade(&host._navigation),
            &mut host.tokens,
        )?;
        host.watch()?;
        if let Some(url) = initial_url {
            host.window.set_address_url(url.as_str());
            host_nav::navigate(&host.web, NavAction::Go(url))?;
        } else {
            host.load_start_page()?;
        }
        Ok(host)
    }

    pub fn refresh_language(&self) -> Result<()> {
        self.window.refresh_language()?;
        if self.on_start_page {
            self.load_start_page()?;
        }
        Ok(())
    }

    fn load_start_page(&self) -> Result<()> {
        let html = picker_start_page::render_html();
        let wide = to_wide_nul(&html)?;
        // SAFETY: NavigateToString renders our local offline start page on this STA.
        unsafe { self.web.NavigateToString(PCWSTR(wide.as_ptr())) }?;
        if let Some(visual) = self.window.view.borrow().composition.as_ref() {
            let _ = visual.commit();
        }
        Ok(())
    }

    fn leave_start_page(&mut self) -> Result<()> {
        if !self.on_start_page {
            return Ok(());
        }
        self.on_start_page = false;
        self.start_page_ready = true;
        self.start_page_retry_at = None;
        // SAFETY: Disables WebMessage bridge before loading untrusted external web content.
        let _ = unsafe {
            self.web
                .Settings()
                .and_then(|settings| settings.SetIsWebMessageEnabled(false))
        };
        self.window.reveal_navigation_bar()
    }

    fn navigate_real_url(&mut self, url: WebUrl) -> Result<()> {
        self.leave_start_page()?;
        self.window.set_address_url(url.as_str());
        host_nav::navigate(&self.web, NavAction::Go(url))?;
        let _ = focus::focus_page(self.window.handle()?, &self.controller.controller);
        Ok(())
    }

    fn watch(&mut self) -> Result<()> {
        let weak = Rc::downgrade(&self.callbacks);
        let nav = NavigationCompletedEventHandler::create(Box::new(move |_, _| {
            if let Some(callbacks) = weak.upgrade() {
                callbacks.loaded.set(true);
                callbacks.source_changed.set(true);
                callbacks.wake();
            }
            Ok(())
        }));
        self.tokens.register(
            &self.web,
            &nav,
            ICoreWebView2::add_NavigationCompleted,
            ICoreWebView2::remove_NavigationCompleted,
        )?;
        let weak = Rc::downgrade(&self.callbacks);
        let source = SourceChangedEventHandler::create(Box::new(move |_, _| {
            if let Some(callbacks) = weak.upgrade() {
                callbacks.source_changed.set(true);
                callbacks.wake();
            }
            Ok(())
        }));
        self.tokens.register(
            &self.web,
            &source,
            ICoreWebView2::add_SourceChanged,
            ICoreWebView2::remove_SourceChanged,
        )?;
        let weak = Rc::downgrade(&self.callbacks);
        let msg = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            if let (Some(callbacks), Some(args)) = (weak.upgrade(), args) {
                let mut raw = PWSTR::null();
                // SAFETY: Reads the UTF-16 JSON payload from our local start page on this STA.
                if unsafe { args.TryGetWebMessageAsString(&mut raw) }.is_ok() {
                    let payload = take_pwstr(raw);
                    if let Ok(val) = serde_json::from_str::<Value>(&payload) {
                        match val["type"].as_str() {
                            Some("ready") => {
                                callbacks.start_page_ready.set(true);
                                callbacks.wake();
                            }
                            Some("submit") => {
                                if let Some(query) = val["query"].as_str() {
                                    *callbacks.action.borrow_mut() =
                                        Some(PickerAction::SubmitStartQuery(query.to_owned()));
                                    callbacks.wake();
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            Ok(())
        }));
        self.tokens.register(
            &self.web,
            &msg,
            ICoreWebView2::add_WebMessageReceived,
            ICoreWebView2::remove_WebMessageReceived,
        )?;
        let weak = Rc::downgrade(&self.callbacks);
        let keys = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            if let (Some(callbacks), Some(args)) = (weak.upgrade(), args) {
                let action = match callbacks.input.accelerator(&args, true)? {
                    Some(KeyAction::Escape) => PickerAction::Cancel,
                    Some(KeyAction::Reload) => PickerAction::Reload,
                    Some(KeyAction::Handled) | None => return Ok(()),
                };
                *callbacks.action.borrow_mut() = Some(action);
                callbacks.wake();
            }
            Ok(())
        }));
        self.tokens.register(
            &self.controller.controller,
            &keys,
            ICoreWebView2Controller::add_AcceleratorKeyPressed,
            ICoreWebView2Controller::remove_AcceleratorKeyPressed,
        )
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.load_at
            .into_iter()
            .chain(self.start_page_retry_at)
            .chain(self.metrics.as_ref().map(|reading| reading.deadline))
            .min()
    }

    pub fn tick(&mut self, now: Instant) -> Result<Option<PickerResult>> {
        self.window.sync_address_bar_visibility();
        let native_action = self.window.view.borrow_mut().action.take();
        let callback_action = self.callbacks.action.borrow_mut().take();
        match native_action.or(callback_action) {
            Some(PickerAction::Cancel) => return Ok(Some(PickerResult::Cancel)),
            Some(PickerAction::ToggleAlwaysOnTop) => {
                let _ = self.window.toggle_always_on_top();
            }
            Some(PickerAction::Back) if self.metrics.is_none() => {
                let _ = host_nav::navigate(&self.web, NavAction::Back);
            }
            Some(PickerAction::Reload) if self.metrics.is_none() => {
                let _ = host_nav::navigate(&self.web, NavAction::Reload);
            }
            Some(PickerAction::NavigateUrl(url)) if self.metrics.is_none() => {
                self.navigate_real_url(url)?;
            }
            Some(PickerAction::SubmitStartQuery(query))
                if self.on_start_page && self.metrics.is_none() =>
            {
                if let Some(url) = resolve_launcher_input(&query)
                    .and_then(|resolved| WebUrl::parse(&resolved).ok())
                {
                    self.navigate_real_url(url)?;
                }
            }
            Some(PickerAction::Commit(rect, mods)) if self.metrics.is_none() => {
                self.read_metrics(rect, mods, now)?;
            }
            Some(_) | None => {}
        }

        if self.callbacks.source_changed.replace(false) {
            let mut raw = PWSTR::null();
            // SAFETY: Reads the current URL from this live STA WebView2.
            if unsafe { self.web.Source(&mut raw) }.is_ok() {
                let current = take_pwstr(raw);
                if WebUrl::parse(&current).is_ok() {
                    let _ = self.leave_start_page();
                    self.window.set_address_url(&current);
                }
            }
        }

        if self.on_start_page && !self.start_page_ready {
            if self.callbacks.start_page_ready.replace(false) {
                self.start_page_ready = true;
                self.start_page_retry_at = None;
                self.load_at = None;
                self.window.view.borrow_mut().finish_loading()?;
                if let Some(visual) = self.window.view.borrow().composition.as_ref() {
                    let _ = visual.commit();
                }
                // SAFETY: Re-syncs parent geometry after start-page DOM ready on this STA.
                let _ = unsafe {
                    self.controller
                        .controller
                        .NotifyParentWindowPositionChanged()
                };
                let _ = focus::focus_page(self.window.handle()?, &self.controller.controller);
                tracing::info!("Web picker start page ready");
            } else if self.start_page_retry_at.is_some_and(|at| now >= at) {
                if self.start_page_retries < START_PAGE_MAX_RETRIES {
                    self.start_page_retries += 1;
                    self.start_page_retry_at = Some(now + START_PAGE_RETRY_WAIT);
                    let _ = self.load_start_page();
                    // SAFETY: Re-syncs controller position during start-page initialization retry.
                    let _ = unsafe {
                        self.controller
                            .controller
                            .NotifyParentWindowPositionChanged()
                    };
                } else {
                    self.start_page_retry_at = None;
                }
            }
        }

        let loaded = self.callbacks.loaded.replace(false);
        let ready = if self.on_start_page {
            self.load_at.is_some_and(|at| now >= at)
        } else {
            self.load_at.is_some_and(|at| loaded || now >= at)
        };
        if ready {
            self.load_at = None;
            self.start_page_retry_at = None;
            self.window.view.borrow_mut().finish_loading()?;
            let _ = focus::focus_page(self.window.handle()?, &self.controller.controller);
            tracing::info!("Web picker ready");
        }
        if let Some(reading) = &self.metrics {
            if let Some(result) = reading.reply.take() {
                let selection = self.selection(&result?, reading.rect, reading.modifiers)?;
                self.metrics = None;
                return Ok(Some(PickerResult::Select(selection)));
            }
            if now >= reading.deadline {
                return Err(Error::from_hresult(E_UNEXPECTED));
            }
        }
        Ok(None)
    }

    fn read_metrics(&mut self, rect: ScreenRect, modifiers: Modifiers, now: Instant) -> Result<()> {
        let reply = Reply::new(&self.callbacks.sink);
        let weak = Rc::downgrade(&reply);
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |status, json| {
            if let Some(reply) = weak.upgrade() {
                reply.complete(status.map(|()| json));
            }
            Ok(())
        }));
        // SAFETY: Only the picker's own live WebView is queried, using a static script.
        unsafe { self.web.ExecuteScript(METRICS, &handler) }?;
        self.metrics = Some(ReadingMetrics {
            reply,
            rect,
            modifiers,
            deadline: now + METRICS_WAIT,
        });
        Ok(())
    }

    fn selection(
        &self,
        json: &str,
        rect: ScreenRect,
        modifiers: Modifiers,
    ) -> Result<PickerSelection> {
        let invalid = || Error::from_hresult(E_INVALIDARG);
        let value: Value = serde_json::from_str(json).map_err(|_| invalid())?;
        let width = value["width"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(invalid)?;
        let height = value["height"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(invalid)?;
        let client = value["client"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(invalid)?;
        let url = value["url"]
            .as_str()
            .and_then(|url| WebUrl::parse(url).ok())
            .ok_or_else(invalid)?;
        let geometry = self.window.view.borrow().geometry;
        let k0 = geometry.monitor_scale;
        let clip = WebClipSpec {
            title_hint: value["title"]
                .as_str()
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| url.host())
                .chars()
                .take(128)
                .collect(),
            url,
            viewport: SourceViewport {
                width_css: width,
                height_css: height,
                dpr: value["dpr"].as_f64().map_or(k0, |n| n as f32),
                scrollbar_w_css: width.saturating_sub(client).min(40) as u16,
            },
            region: geometry.selection_to_css(rect),
            scroll: CssPoint {
                x: value["x"].as_f64().unwrap_or_default().max(0.0) as f32,
                y: value["y"].as_f64().unwrap_or_default().max(0.0) as f32,
            },
            strategy: ClipStrategy::VisualOffset,
            scrollbar: ScrollbarPolicy::TransparentGutter,
            cookie_policy: CookiePolicy::Off,
            origin: ClipOrigin::Picker,
            muted: host_nav::read_muted(&self.web, self.window.view.borrow().machine.is_muted()),
            reload_every_s: None,
            user_agent: UserAgentKind::Desktop,
            hide_selectors: Vec::new(),
        }
        .validated()
        .map_err(|_| invalid())?;
        let frame = geometry.selection_to_screen(rect, self.window.work.origin());
        Ok(PickerSelection {
            clip: Box::new(clip),
            frame,
            k0,
            modifiers,
        })
    }

    pub fn hide(&self) {
        if let Ok(hwnd) = self.window.handle() {
            self.callbacks.input.forward.leave();
            self.callbacks.input.forward.release(hwnd);
        }
        self.window.hide();
    }

    pub fn retire(&mut self) {
        self.hide();
        // SAFETY: The cancelled picker still owns its STA controller. Keep its
        // profile alive while hiding the WebView during the engine grace period.
        let _ = unsafe { self.controller.controller.SetIsVisible(false) };
        self.lease.take();
    }

    pub fn reparent(&mut self, hwnd: HWND) -> Result<ICoreWebView2CompositionController> {
        self.tokens.clear();
        // SAFETY: Both the picker and the new widget are live on the controller's STA.
        unsafe {
            self.controller.controller.SetParentWindow(hwnd)?;
            self.controller
                .controller
                .NotifyParentWindowPositionChanged()?;
        }
        self.controller.disarm();
        Ok(self.composition.clone())
    }
}

impl Drop for PickerHost {
    fn drop(&mut self) {
        self.tokens.clear();
        self.hide();
        self.controller.close();
    }
}
