mod activation;
mod callbacks;
mod chrome_render;
mod composition;
mod context_menu_web;
mod cookies;
mod css_inject;
mod engine;
mod env_options;
mod focus;
mod host;
mod host_events;
pub(crate) mod host_nav;
mod input_forward;
mod lease;
mod phase;
mod picker_address_bar;
mod picker_compact_bar;
mod picker_compact_render;
mod picker_host;
mod picker_start_page;
mod portal_apply;
mod preview;
mod profile;
mod runtime_probe;
mod session_cookies;
mod teardown;
#[cfg(test)]
mod tests;
mod web_picker_render;
mod web_picker_window;
mod window;
mod window_proc;
mod window_proc_interactive;

use std::{cell::RefCell, collections::HashSet, rc::Rc, sync::Arc, time::Instant};

use pinlet_core::{
    config::WebConfig,
    controller::WebEvent,
    geometry::ScreenRect,
    hotkey::HotkeySpec,
    web::{
        cookie::CookieRecord,
        input_mode::{InputEffect, WebInputMode},
    },
    widget::WidgetId,
};
use pinlet_platform::{
    web::{
        ClearScope, GeometryCommit, NavAction, WebCreate, WebEngineState, WebError, WebPickRequest,
        WebPicker, WebRuntimeInfo, WebWidgetEngine,
    },
    EventSink, PlatformPaths, WidgetPatch,
};

use self::engine::EngineCore;

pub(crate) struct WindowsWebEngine(Rc<RefCell<EngineCore>>);
pub(crate) struct WindowsWebPicker(Rc<RefCell<EngineCore>>);

impl WindowsWebEngine {
    pub(crate) fn new(paths: PlatformPaths, sink: Arc<dyn EventSink>) -> Self {
        Self(Rc::new(RefCell::new(EngineCore::new(paths, sink))))
    }

    pub(crate) fn picker(&self) -> WindowsWebPicker {
        WindowsWebPicker(Rc::clone(&self.0))
    }
}

impl WebWidgetEngine for WindowsWebEngine {
    fn runtime_info(&self) -> WebRuntimeInfo {
        self.0.borrow().runtime_info()
    }
    fn engine_state(&self) -> WebEngineState {
        self.0.borrow().state()
    }
    fn live_count(&self) -> usize {
        self.0.borrow().hosts.len()
    }

    fn create(&mut self, spec: WebCreate) -> Result<(), WebError> {
        self.0.borrow_mut().create(spec)
    }

    fn apply_patch(&mut self, id: WidgetId, patch: WidgetPatch) {
        self.0.borrow_mut().patch(id, patch);
    }

    fn apply_geometry(&mut self, id: WidgetId, _: f32, frame: ScreenRect, commit: GeometryCommit) {
        self.0.borrow_mut().apply_geometry(id, frame, commit);
    }

    fn set_input_mode(&mut self, id: WidgetId, mode: WebInputMode, effects: &[InputEffect]) {
        self.0.borrow_mut().set_input_mode(id, mode, effects);
    }

    fn navigate(&mut self, id: WidgetId, action: NavAction) {
        if let Some(host) = self.0.borrow_mut().hosts.get_mut(&id) {
            let result = host.navigate(action);
            host.log(result);
        }
    }

    fn set_muted(&mut self, id: WidgetId, muted: bool) {
        self.0.borrow_mut().set_muted(id, muted);
    }

    fn sync_cookies(&mut self, id: WidgetId, cookies: Vec<CookieRecord>) {
        self.0.borrow_mut().sync_cookies(id, cookies);
    }

    fn toggle_interactive_at_cursor(&mut self) {
        self.0.borrow().toggle_interactive_at_cursor();
    }

    fn capture_preview(&mut self, id: WidgetId, request_id: u64) {
        let mut engine = self.0.borrow_mut();
        if let Some(host) = engine.hosts.get_mut(&id) {
            if host.capture_preview(request_id).is_ok() {
                return;
            }
        }
        engine.send(WebEvent::Preview {
            request_id,
            result: Err("Could not capture the web preview".into()),
        });
    }

    fn clear_data(&mut self, scope: ClearScope) {
        self.0.borrow_mut().clear_data(scope);
    }
    fn destroy(&mut self, id: WidgetId) {
        self.0.borrow_mut().destroy(id, Instant::now());
    }
    fn shutdown(&mut self) {
        self.0.borrow_mut().shutdown(Instant::now());
    }
    fn next_deadline(&self) -> Option<Instant> {
        self.0.borrow().next_deadline()
    }
    fn on_timer(&mut self, now: Instant) {
        self.0.borrow_mut().timer(now);
    }

    fn set_saved_hosts(&mut self, hosts: HashSet<String>) {
        self.0.borrow_mut().saved_hosts = hosts;
    }
    fn set_click_through_shortcut(&mut self, shortcut: Option<HotkeySpec>) {
        self.0.borrow_mut().click_through_shortcut = shortcut;
    }

    fn refresh_language(&mut self) {
        for host in self.0.borrow().hosts.values() {
            let result = host.window.view.borrow_mut().redraw();
            host.log(result);
        }
    }

    fn configure(&mut self, config: &WebConfig) {
        self.0.borrow_mut().update_web_config(config);
    }
}

impl WebPicker for WindowsWebPicker {
    fn begin(&mut self, req: WebPickRequest) -> Result<(), WebError> {
        self.0.borrow_mut().begin_picker(req)
    }

    fn cancel(&mut self) {
        self.0.borrow_mut().cancel_picker(Instant::now());
    }

    fn is_active(&self) -> bool {
        self.0.borrow().picker_is_active()
    }

    fn refresh_language(&mut self) {
        if let Err(error) = self.0.borrow().refresh_picker_language() {
            tracing::warn!(%error, "Could not redraw the web picker after changing language");
        }
    }
}
