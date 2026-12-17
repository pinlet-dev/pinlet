use std::{
    cell::Cell,
    rc::{Rc, Weak},
    sync::{Arc, Weak as SyncWeak},
    time::{Duration, Instant},
};

use pinlet_core::{
    controller::{AppEvent, WebEvent},
    web::{
        input_mode::{ExitReason, ModeRequest, WebInputMode},
        portal::PortalGeometry,
    },
    widget::WidgetId,
};
use pinlet_platform::EventSink;
use webview2_com::{AcceleratorKeyPressedEventHandler, Microsoft::Web::WebView2::Win32::*};
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Input::KeyboardAndMouse::{VK_ESCAPE, VK_F5, VK_PROCESSKEY},
            WindowsAndMessaging::*,
        },
    },
};

use crate::win_util::lparam::loword;

use super::{activation, host_events::TokenBag, input_forward::InputForward};

const IME_GRACE: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ImeTracker {
    composing: bool,
    until: Option<Instant>,
}

impl ImeTracker {
    pub fn transition(&mut self, composing: bool, now: Instant) {
        self.composing = composing;
        self.until = (!composing).then_some(now + IME_GRACE);
    }

    pub fn process_key(&mut self, now: Instant) {
        self.until = Some(now + IME_GRACE);
    }

    pub fn suppress_escape(self, now: Instant) -> bool {
        self.composing || self.until.is_some_and(|until| now < until)
    }
}

pub(super) struct InteractiveInput {
    pub forward: InputForward,
    pub mode: Cell<WebInputMode>,
    pub previous: Cell<HWND>,
    pub reload: Cell<bool>,
    pub ime: Cell<ImeTracker>,
    keys: Cell<KeyState>,
    loss_at: Cell<Option<Instant>>,
    browser_pid: u32,
}

impl InteractiveInput {
    pub fn new(composition: ICoreWebView2CompositionController, browser_pid: u32) -> Rc<Self> {
        Rc::new(Self {
            forward: InputForward::new(composition),
            mode: Cell::new(WebInputMode::Pin),
            previous: Cell::new(HWND::default()),
            reload: Cell::new(false),
            ime: Cell::new(ImeTracker::default()),
            keys: Cell::new(KeyState::default()),
            loss_at: Cell::new(None),
            browser_pid,
        })
    }

    pub fn message(
        &self,
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        geometry: &PortalGeometry,
        dispatch: impl FnOnce(Option<ModeRequest>),
    ) -> Option<LRESULT> {
        if self.mode.get() != WebInputMode::Interactive {
            return None;
        }
        match message {
            WM_SETFOCUS => {
                // Immediately move focus into WebView2 after host HWND completes WM_SETFOCUS
                // on the same UI thread so Chinese IME candidate windows track the caret.
                self.forward.move_focus();
                None
            }
            WM_ACTIVATE => {
                let loss = (loword(wparam.0) == WA_INACTIVE as u16)
                    .then(|| activation::deadline(hwnd, HWND(lparam.0 as *mut _), self.browser_pid))
                    .flatten();
                self.loss_at.set(loss);
                if loss.is_some() {
                    dispatch(None);
                }
                None
            }
            WM_IME_STARTCOMPOSITION | WM_IME_ENDCOMPOSITION => {
                let composing = message == WM_IME_STARTCOMPOSITION;
                self.set_composing(composing);
                dispatch(Some(ModeRequest::ImeComposing(composing)));
                None
            }
            WM_CONTEXTMENU if lparam.0 == -1 => Some(LRESULT(0)),
            _ => self
                .forward
                .message(hwnd, message, wparam, lparam, geometry),
        }
    }

    pub fn set_composing(&self, composing: bool) {
        let mut tracker = self.ime.get();
        tracker.transition(composing, Instant::now());
        self.ime.set(tracker);
    }

    pub fn clear_transient_state(&self) {
        self.loss_at.set(None);
        self.ime.set(ImeTracker::default());
    }

    pub fn begin_mode(&self) {
        self.clear_transient_state();
        self.keys.set(KeyState::default());
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.loss_at.get()
    }

    pub fn take_focus_loss(&self, hwnd: HWND, now: Instant) -> bool {
        let Some(at) = self.loss_at.get() else {
            return false;
        };
        if now < at {
            return false;
        }
        self.loss_at.set(None);
        self.mode.get() == WebInputMode::Interactive
            && activation::confirmed_loss(now, at, || {
                !activation::keeps_focus(hwnd, activation::foreground(), self.browser_pid)
            })
    }

    pub fn accelerator(
        &self,
        args: &ICoreWebView2AcceleratorKeyPressedEventArgs,
        picker: bool,
    ) -> Result<Option<KeyAction>> {
        let mut virtual_key = 0;
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
        let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
        // SAFETY: The focused WebView2 controller supplies live event args and writable out fields.
        unsafe {
            args.VirtualKey(&mut virtual_key)?;
            args.KeyEventKind(&mut kind)?;
            args.PhysicalKeyStatus(&mut status)?;
        }
        let down = matches!(
            kind,
            COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN | COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
        );
        let mut keys = self.keys.get();
        let mut ime = self.ime.get();
        let action = keys.handle(
            &mut ime,
            KeyEvent {
                key: virtual_key,
                down,
                repeat: status.WasKeyDown.as_bool(),
            },
            self.mode.get() == WebInputMode::Interactive || picker,
            Instant::now(),
        );
        self.keys.set(keys);
        self.ime.set(ime);
        if action.is_some() {
            // SAFETY: The handled flag is set on the event currently being dispatched.
            unsafe {
                args.SetHandled(true)?;
            }
        }
        Ok(action)
    }
}

pub(super) fn install(
    controller: &ICoreWebView2Controller,
    input: Weak<InteractiveInput>,
    id: WidgetId,
    sink: &Arc<dyn EventSink>,
    tokens: &mut TokenBag,
) -> Result<()> {
    let sink: SyncWeak<dyn EventSink> = Arc::downgrade(sink);
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        if let (Some(input), Some(sink), Some(args)) = (input.upgrade(), sink.upgrade(), args) {
            match input.accelerator(&args, false)? {
                Some(KeyAction::Escape) => sink.send(AppEvent::Web(WebEvent::Mode {
                    id,
                    req: ModeRequest::Exit(ExitReason::EscKey),
                })),
                Some(KeyAction::Reload) => {
                    input.reload.set(true);
                    sink.send(AppEvent::Web(WebEvent::PlatformWork));
                }
                Some(KeyAction::Handled) | None => {}
            }
        }
        Ok(())
    }));
    tokens.register(
        controller,
        &handler,
        ICoreWebView2Controller::add_AcceleratorKeyPressed,
        ICoreWebView2Controller::remove_AcceleratorKeyPressed,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KeyAction {
    Escape,
    Reload,
    Handled,
}

struct KeyEvent {
    key: u32,
    down: bool,
    repeat: bool,
}

#[derive(Clone, Copy, Default)]
struct KeyState {
    handled_key: Option<u32>,
}

impl KeyState {
    fn handle(
        &mut self,
        ime: &mut ImeTracker,
        event: KeyEvent,
        active: bool,
        now: Instant,
    ) -> Option<KeyAction> {
        let KeyEvent { key, down, repeat } = event;
        if key == u32::from(VK_PROCESSKEY.0) {
            if active && down {
                ime.process_key(now);
            }
            return None;
        }
        if self.handled_key == Some(key) {
            if !down {
                self.handled_key = None;
            }
            return Some(KeyAction::Handled);
        }
        if !active || !down || repeat {
            return None;
        }
        let action = match key {
            k if k == u32::from(VK_ESCAPE.0) && !ime.suppress_escape(now) => KeyAction::Escape,
            k if k == u32::from(VK_F5.0) => KeyAction::Reload,
            _ => return None,
        };
        self.handled_key = Some(key);
        Some(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: u32, down: bool) -> KeyEvent {
        KeyEvent {
            key,
            down,
            repeat: false,
        }
    }
    const ESC: u32 = VK_ESCAPE.0 as u32;

    #[test]
    fn im01_composition_blocks_escape_until_after_the_end() {
        let now = Instant::now();
        let mut ime = ImeTracker::default();
        ime.transition(true, now);
        assert!(ime.suppress_escape(now + Duration::from_secs(4)));
        ime.transition(false, now);
        assert!(ime.suppress_escape(now));
        assert!(!ime.suppress_escape(now + IME_GRACE));
    }
    #[test]
    fn im02_processkey_is_never_handled_and_protects_candidate_escape() {
        let now = Instant::now();
        let mut keys = KeyState::default();
        let mut ime = ImeTracker::default();
        assert_eq!(
            keys.handle(&mut ime, key(u32::from(VK_PROCESSKEY.0), true), true, now),
            None
        );
        assert_eq!(keys.handle(&mut ime, key(ESC, true), true, now), None);
        assert_eq!(
            keys.handle(&mut ime, key(ESC, true), true, now + IME_GRACE),
            Some(KeyAction::Escape)
        );
    }
    #[test]
    fn im03_cancelling_composition_does_not_consume_its_escape() {
        let now = Instant::now();
        let mut ime = ImeTracker::default();
        ime.transition(true, now);
        let mut keys = KeyState::default();
        assert_eq!(keys.handle(&mut ime, key(ESC, true), true, now), None);
        ime.transition(false, now);
        assert_eq!(keys.handle(&mut ime, key(ESC, false), true, now), None);
    }
    #[test]
    fn im04_escape_keyup_stays_handled_across_pin_transition() {
        let now = Instant::now();
        let mut ime = ImeTracker::default();
        let mut keys = KeyState::default();
        assert_eq!(
            keys.handle(&mut ime, key(ESC, true), true, now),
            Some(KeyAction::Escape)
        );
        assert_eq!(
            keys.handle(&mut ime, key(ESC, false), false, now),
            Some(KeyAction::Handled)
        );
        assert_eq!(keys.handle(&mut ime, key(ESC, true), false, now), None);
    }
}
