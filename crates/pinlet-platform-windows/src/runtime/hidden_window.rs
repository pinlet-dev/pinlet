use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use pinlet_core::geometry::ScreenRect;
use pinlet_platform::StreamId;
use windows::{
    core::{w, Error, Result, BOOL},
    Win32::{
        Foundation::{E_FAIL, HWND, LPARAM, LRESULT, WPARAM},
        UI::WindowsAndMessaging::{
            RegisterWindowMessageW, HWND_MESSAGE, PBT_APMRESUMEAUTOMATIC, WINDOW_EX_STYLE, WM_APP,
            WM_CLOSE, WM_CREATE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY,
            WM_POWERBROADCAST, WM_SETTINGCHANGE, WM_WTSSESSION_CHANGE, WNDCLASS_STYLES,
            WS_EX_TOOLWINDOW, WS_POPUP, WTS_SESSION_UNLOCK,
        },
    },
};

use crate::{
    capture::notify::{WM_APP_FRAME, WM_APP_REBUILD_GFX},
    win_util::{
        raii::OwnedHwnd,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
    },
};

pub(crate) const HIDDEN_WINDOW_CLASS: &str = "PinletHiddenWnd";
pub(crate) const WM_APP_WAKE: u32 = WM_APP + 1;
pub(crate) const WM_APP_TRAY: u32 = WM_APP + 2;
pub(crate) const WM_APP_SECOND_INSTANCE: u32 = WM_APP + 4;
const WM_APP_WEB_PROBE: u32 = WM_APP + 20;
const WM_APP_COMPANION_PROBE: u32 = WM_APP + 21;

static HIDDEN_CLASS: WindowClass = WindowClass::new(HIDDEN_WINDOW_CLASS, WNDCLASS_STYLES(0));
static BROADCAST_CLASS: WindowClass = WindowClass::new("PinletBroadcastWnd", WNDCLASS_STYLES(0));

const NOTIFY_FOR_THIS_SESSION: u32 = 0;

// These two SDK exports need no additional windows crate features.
#[link(name = "wtsapi32")]
extern "system" {
    fn WTSRegisterSessionNotification(hwnd: HWND, flags: u32) -> BOOL;
    fn WTSUnRegisterSessionNotification(hwnd: HWND) -> BOOL;
}

pub(super) enum Signal {
    Hotkey(i32),
    Tray(WPARAM, LPARAM),
    TaskbarCreated,
    DisplaysChanged,
    PreferencesChanged,
    DisplayModeChanged,
    RestartCapture,
    Frame(StreamId),
    RebuildGfx,
    SecondInstance,
    WebProbeOpen(u32),
    WebProbeCompanion(bool),
    Quit,
    Warning(String),
}

type Signals = Rc<RefCell<VecDeque<Signal>>>;

pub(super) struct HiddenWindow {
    message: OwnedHwnd,
    broadcast: Rc<OwnedHwnd>,
    signals: Signals,
}

impl HiddenWindow {
    pub(super) fn create() -> Result<Self> {
        // SAFETY: The pointer refers to a static, NUL-terminated registered message name.
        let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        if taskbar_created == 0 {
            return Err(Error::from_thread());
        }
        let signals = Signals::default();
        let procedure = |register_session| Procedure {
            signals: Rc::clone(&signals),
            taskbar_created,
            register_session,
            registered_session: false,
        };

        // Broadcasts are delivered to top-level windows. This invisible tool
        // window also gives the native tray menu a top-level foreground owner.
        let broadcast = BROADCAST_CLASS.create(
            WindowOptions {
                title: "",
                frame: ScreenRect::default(),
                style: WS_POPUP,
                extended_style: WS_EX_TOOLWINDOW,
                owner: None,
            },
            procedure(true),
        )?;
        let message = HIDDEN_CLASS.create(
            WindowOptions {
                title: "",
                frame: ScreenRect::default(),
                style: WS_POPUP,
                extended_style: WINDOW_EX_STYLE(0),
                owner: Some(HWND_MESSAGE),
            },
            procedure(false),
        )?;
        Ok(Self {
            message,
            broadcast: Rc::new(broadcast),
            signals,
        })
    }

    pub(super) fn handles(&self) -> Result<(HWND, HWND)> {
        match (self.message.as_raw(), self.broadcast.as_raw()) {
            (Some(message), Some(broadcast)) => Ok((message, broadcast)),
            _ => Err(Error::new(
                E_FAIL,
                "Pinlet's hidden window closed during initialization",
            )),
        }
    }

    pub(super) fn clipboard_owner(&self) -> Rc<OwnedHwnd> {
        Rc::clone(&self.broadcast)
    }

    pub(super) fn next_signal(&self) -> Option<Signal> {
        self.signals.borrow_mut().pop_front()
    }
}

struct Procedure {
    signals: Signals,
    taskbar_created: u32,
    register_session: bool,
    registered_session: bool,
}

impl WindowProcedure for Procedure {
    fn message(
        &mut self,
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        let signal = match message {
            WM_HOTKEY => Signal::Hotkey(i32::try_from(wparam.0).ok()?),
            WM_APP_TRAY => Signal::Tray(wparam, lparam),
            WM_APP_SECOND_INSTANCE => Signal::SecondInstance,
            WM_APP_WEB_PROBE if wparam.0 <= 12 => Signal::WebProbeOpen(wparam.0 as u32),
            WM_APP_COMPANION_PROBE if wparam.0 <= 1 => Signal::WebProbeCompanion(wparam.0 != 0),
            WM_DISPLAYCHANGE => Signal::DisplayModeChanged,
            WM_DPICHANGED => Signal::DisplaysChanged,
            WM_SETTINGCHANGE => {
                // This includes ImmersiveColorSet and animation setting broadcasts.
                self.signals
                    .borrow_mut()
                    .push_back(Signal::PreferencesChanged);
                Signal::DisplaysChanged
            }
            WM_CLOSE => Signal::Quit,
            WM_CREATE if self.register_session => {
                // SAFETY: This top-level HWND is being created by the calling thread.
                match unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) }.ok()
                {
                    Ok(()) => {
                        self.registered_session = true;
                        return Some(LRESULT(0));
                    }
                    Err(error) => Signal::Warning(format!(
                        "Could not register session notifications: {error}"
                    )),
                }
            }
            WM_DESTROY if self.registered_session => {
                self.registered_session = false;
                // SAFETY: This is the registered HWND and WM_DESTROY precedes its invalidation.
                match unsafe { WTSUnRegisterSessionNotification(hwnd) }.ok() {
                    Ok(()) => return Some(LRESULT(0)),
                    Err(error) => Signal::Warning(format!(
                        "Could not unregister session notifications: {error}"
                    )),
                }
            }
            WM_POWERBROADCAST => {
                if wparam.0 == PBT_APMRESUMEAUTOMATIC as usize {
                    self.signals.borrow_mut().push_back(Signal::RestartCapture);
                }
                return Some(LRESULT(1));
            }
            WM_WTSSESSION_CHANGE if wparam.0 == WTS_SESSION_UNLOCK as usize => {
                Signal::RestartCapture
            }
            WM_APP_WAKE => return Some(LRESULT(0)),
            WM_APP_FRAME => Signal::Frame(StreamId(wparam.0 as u64)),
            WM_APP_REBUILD_GFX => Signal::RebuildGfx,
            message if message == self.taskbar_created => Signal::TaskbarCreated,
            _ => return None,
        };
        self.signals.borrow_mut().push_back(signal);
        Some(LRESULT(0))
    }
}
