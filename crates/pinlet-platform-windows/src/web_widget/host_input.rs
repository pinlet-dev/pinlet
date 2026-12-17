use std::{rc::Rc, time::Instant};

use pinlet_core::{
    config::WebConfig,
    controller::WebEvent,
    web::input_mode::{ExitReason, InputEffect, ModeRequest, WebInputMode},
};
use pinlet_platform::web::{GeometryCommit, NavAction};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2ExecuteScriptCompletedHandler;
use windows::{
    core::{w, Result},
    Win32::Foundation::HWND,
};

use super::WebWidgetHost;
use crate::web_widget::{
    activation::foreground,
    focus::{self, Win32Step},
    window_proc_interactive::InteractiveInput,
};
use crate::{system::motion::animations_enabled, win_util::set_window_always_on_top};

impl WebWidgetHost {
    pub(in crate::web_widget) fn mode(&self) -> WebInputMode {
        self.window
            .view
            .borrow()
            .input_channel
            .as_ref()
            .map_or(WebInputMode::Pin, |input| input.mode.get())
    }

    pub(in crate::web_widget) fn update_input_config(&mut self, config: &WebConfig) {
        self.allow_clipboard_read = config.allow_clipboard_read;
        self._navigation
            .allow_clipboard_read
            .set(self.allow_clipboard_read && self.mode() == WebInputMode::Interactive);
        let mut view = self.window.view.borrow_mut();
        if view.glow.set_color(&config.glow_hex) {
            let result = view.redraw();
            drop(view);
            self.log(result);
        }
    }

    pub(in crate::web_widget) fn apply_mode(
        &mut self,
        mode: WebInputMode,
        effects: &[InputEffect],
    ) -> Result<()> {
        let input = self.input();
        let hwnd = self.window.handle()?;
        input.mode.set(mode);
        if mode == WebInputMode::Interactive {
            self.apply_geometry(self.window.frame(), GeometryCommit::Final)?;
            input.begin_mode();
        }
        self._navigation
            .allow_clipboard_read
            .set(mode == WebInputMode::Interactive && self.allow_clipboard_read);

        let mut acquired = false;
        for step in focus::plan_effects(effects) {
            match step {
                Win32Step::NoActivate(enabled) => {
                    focus::set_no_activate(hwnd, enabled)?;
                    let topmost = self.window.view.borrow().state.always_on_top;
                    set_window_always_on_top(hwnd, topmost)?;
                }
                Win32Step::Foreground => {
                    let previous = foreground();
                    input.previous.set(if previous == hwnd {
                        HWND::default()
                    } else {
                        previous
                    });
                    acquired = focus::request_foreground(hwnd);
                    if !acquired {
                        break;
                    }
                }
                Win32Step::FocusPage => focus::focus_page(hwnd, &self.controller.controller)?,
                Win32Step::BlurPage => {
                    // SAFETY: This script uses no input data and the controller is on its STA.
                    let _ = unsafe {
                        self.web.ExecuteScript(
                            w!("document.activeElement?.blur()"),
                            None::<&ICoreWebView2ExecuteScriptCompletedHandler>,
                        )
                    };
                    focus::clear_focus(hwnd);
                }
                Win32Step::ReleaseCapture => input.forward.release(hwnd),
                Win32Step::MouseLeave => input.forward.leave(),
                Win32Step::Glow(active) => {
                    let animate = animations_enabled().unwrap_or(true);
                    let mut view = self.window.view.borrow_mut();
                    view.glow.set(active, Instant::now(), animate);
                    view.redraw()?;
                }
                Win32Step::RestoreForeground => focus::restore_previous(hwnd, input.previous.get()),
            }
        }
        if mode == WebInputMode::Interactive {
            self.send(WebEvent::Mode {
                id: self.id(),
                req: if acquired {
                    ModeRequest::ForegroundAcquired
                } else {
                    ModeRequest::ForegroundDenied
                },
            });
            tracing::debug!(id = %self.id(), acquired, "Web foreground request completed");
        } else {
            input.clear_transient_state();
            input.previous.set(HWND::default());
            self.apply_geometry(self.window.frame(), GeometryCommit::Final)?;
        }
        Ok(())
    }

    pub(super) fn mode_deadline(&self) -> Option<Instant> {
        let view = self.window.view.borrow();
        view.glow
            .deadline()
            .into_iter()
            .chain(
                view.input_channel
                    .as_ref()
                    .and_then(|input| input.deadline()),
            )
            .min()
    }

    pub(super) fn tick_mode(&mut self, now: Instant) -> Result<()> {
        let input = self.input();
        if input.take_focus_loss(self.window.handle()?, now) {
            self.send(WebEvent::Mode {
                id: self.id(),
                req: ModeRequest::Exit(ExitReason::FocusLost),
            });
        }
        if input.reload.replace(false) {
            self.navigate(NavAction::Reload)?;
        }
        let mut view = self.window.view.borrow_mut();
        if view.glow.advance(now) {
            view.redraw()?;
        }
        Ok(())
    }

    fn input(&self) -> Rc<InteractiveInput> {
        Rc::clone(
            self.window
                .view
                .borrow()
                .input_channel
                .as_ref()
                .expect("attached controller owns input"),
        )
    }
}
