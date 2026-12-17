//! Minimal native Win32 URL input dialog for creating independent WebView2 widgets
//! when the foreground app is not a browser or is showing an internal browser page.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use pinlet_core::{
    controller::{AppEvent, WebEvent},
    web::{resolve_launcher_input, WebUrl},
};
use pinlet_platform::EventSink;
use windows::{
    core::{w, Result, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{GetStockObject, DEFAULT_GUI_FONT},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN},
            WindowsAndMessaging::{
                CallWindowProcW, CreateWindowExW, GetParent, GetWindowLongPtrW, GetWindowTextW,
                PostMessageW, SendMessageW, SetForegroundWindow, SetWindowDisplayAffinity,
                SetWindowLongPtrW, SetWindowTextW, ShowWindow, ES_AUTOHSCROLL, GWLP_USERDATA,
                GWLP_WNDPROC, HMENU, SW_SHOWNORMAL, WDA_EXCLUDEFROMCAPTURE, WM_CLOSE, WM_COMMAND,
                WM_KEYDOWN, WM_SETFONT, WNDCLASS_STYLES, WNDPROC, WS_BORDER, WS_CAPTION, WS_CHILD,
                WS_EX_CLIENTEDGE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU,
                WS_TABSTOP, WS_VISIBLE,
            },
        },
    },
};

use crate::{
    runtime::dpi::dip_to_px,
    system::locale,
    win_util::{
        lparam::loword,
        raii::OwnedHwnd,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
        wstr::to_wide_nul,
    },
};

use super::window;

const ID_OK: usize = 1001;
const ID_CANCEL: usize = 1002;
const BS_DEFPUSHBUTTON_STYLE: u32 = 0x0001;

static PROMPT_CLASS: WindowClass = WindowClass::new("Pinlet.UrlPrompt", WNDCLASS_STYLES(0))
    .with_arrow_cursor()
    .with_app_icon()
    .with_capture_affinity();

struct PromptState {
    edit: HWND,
    error_label: HWND,
    closed: bool,
    emitted: bool,
}

pub(super) struct UrlPromptWindow {
    _window: OwnedHwnd,
    state: Rc<RefCell<PromptState>>,
}

impl UrlPromptWindow {
    pub(super) fn open(sink: Arc<dyn EventSink>) -> Result<Self> {
        let monitor = window::cursor_monitor()?;
        let dpi = monitor.dpi;
        let frame = window::centered(monitor.work_area, dpi, 460.0, 152.0);
        let s = locale::strings();

        let state = Rc::new(RefCell::new(PromptState {
            edit: HWND::default(),
            error_label: HWND::default(),
            closed: false,
            emitted: false,
        }));

        let window = PROMPT_CLASS.create(
            WindowOptions {
                title: s.url_prompt_title,
                frame,
                style: WS_POPUP | WS_CAPTION | WS_SYSMENU,
                extended_style: WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                owner: None,
            },
            PromptProcedure {
                state: Rc::clone(&state),
                sink,
            },
        )?;
        let hwnd = window
            .as_raw()
            .ok_or_else(windows::core::Error::from_thread)?;
        // SAFETY: Excludes the URL prompt from captures unconditionally.
        let _ = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) };

        let px = |dip: f32| dip_to_px(dip, dpi) as i32;
        // SAFETY: Retrieves current module handle and system UI font for standard Win32 child controls.
        let (module, font) = unsafe {
            (
                GetModuleHandleW(PCWSTR::null())?,
                GetStockObject(DEFAULT_GUI_FONT),
            )
        };
        let hint_text = to_wide_nul(s.url_prompt_hint)?;
        let confirm_text = to_wide_nul(s.url_prompt_confirm)?;
        let cancel_text = to_wide_nul(s.cancel)?;

        // SAFETY: Creates standard Win32 child controls owned by the live dialog HWND on the UI thread.
        unsafe {
            let label = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                PCWSTR(hint_text.as_ptr()),
                WS_CHILD | WS_VISIBLE,
                px(16.0),
                px(12.0),
                px(412.0),
                px(20.0),
                Some(hwnd),
                None,
                Some(module.into()),
                None,
            )?;
            SendMessageW(
                label,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );

            let edit = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                w!("EDIT"),
                w!(""),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | WS_BORDER
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                px(16.0),
                px(36.0),
                px(412.0),
                px(26.0),
                Some(hwnd),
                None,
                Some(module.into()),
                None,
            )?;
            SendMessageW(
                edit,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
            let prev_proc =
                SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_subclass_proc as *const () as isize);
            SetWindowLongPtrW(edit, GWLP_USERDATA, prev_proc);

            let error_label = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!(""),
                WS_CHILD | WS_VISIBLE,
                px(16.0),
                px(66.0),
                px(260.0),
                px(20.0),
                Some(hwnd),
                None,
                Some(module.into()),
                None,
            )?;
            SendMessageW(
                error_label,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );

            let ok_btn = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                PCWSTR(confirm_text.as_ptr()),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_DEFPUSHBUTTON_STYLE),
                px(252.0),
                px(74.0),
                px(84.0),
                px(28.0),
                Some(hwnd),
                Some(HMENU(ID_OK as *mut _)),
                Some(module.into()),
                None,
            )?;
            SendMessageW(
                ok_btn,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );

            let cancel_btn = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                PCWSTR(cancel_text.as_ptr()),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                px(344.0),
                px(74.0),
                px(84.0),
                px(28.0),
                Some(hwnd),
                Some(HMENU(ID_CANCEL as *mut _)),
                Some(module.into()),
                None,
            )?;
            SendMessageW(
                cancel_btn,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );

            {
                let mut st = state.borrow_mut();
                st.edit = edit;
                st.error_label = error_label;
            }

            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(edit));
        }

        Ok(Self {
            _window: window,
            state,
        })
    }

    pub(super) fn is_closed(&self) -> bool {
        self.state.borrow().closed
    }
}

struct PromptProcedure {
    state: Rc<RefCell<PromptState>>,
    sink: Arc<dyn EventSink>,
}

impl PromptProcedure {
    fn submit(&self) {
        let edit = self.state.borrow().edit;
        let text = read_edit_text(edit);
        if let Some(url) = resolve_launcher_input(&text).and_then(|s| WebUrl::parse(&s).ok()) {
            let mut st = self.state.borrow_mut();
            if !st.emitted {
                st.emitted = true;
                st.closed = true;
                self.sink
                    .send(AppEvent::Web(WebEvent::UrlPromptSubmitted(url)));
            }
        } else {
            let err_hwnd = self.state.borrow().error_label;
            if let Ok(msg) = to_wide_nul(locale::strings().url_prompt_invalid) {
                // SAFETY: Updates the live child STATIC control with a NUL-terminated UTF-16 string.
                let _ = unsafe { SetWindowTextW(err_hwnd, PCWSTR(msg.as_ptr())) };
            }
            // SAFETY: Keeps focus inside the edit box so the user can correct the URL.
            let _ = unsafe { SetFocus(Some(edit)) };
        }
    }

    fn cancel(&self) {
        let mut st = self.state.borrow_mut();
        if !st.emitted {
            st.emitted = true;
            st.closed = true;
            self.sink.send(AppEvent::Web(WebEvent::UrlPromptCancelled));
        }
    }
}

impl WindowProcedure for PromptProcedure {
    fn message(
        &mut self,
        _window: HWND,
        message: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_COMMAND => {
                let id = usize::from(loword(wparam.0));
                if id == ID_OK {
                    self.submit();
                    return Some(LRESULT(0));
                }
                if id == ID_CANCEL {
                    self.cancel();
                    return Some(LRESULT(0));
                }
                None
            }
            WM_CLOSE => {
                self.cancel();
                Some(LRESULT(0))
            }
            _ => None,
        }
    }
}

fn read_edit_text(edit: HWND) -> String {
    let mut buffer = [0_u16; 2048];
    // SAFETY: `buffer` is writable with advertised capacity for GetWindowTextW.
    let len = unsafe { GetWindowTextW(edit, &mut buffer) };
    String::from_utf16_lossy(&buffer[..len.max(0) as usize])
}

unsafe extern "system" fn edit_subclass_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_KEYDOWN {
        let vk = wparam.0 as u16;
        if vk == VK_RETURN.0 || vk == VK_ESCAPE.0 {
            // SAFETY: Reads parent HWND of the live subclassed EDIT control on the UI thread.
            if let Ok(parent) = unsafe { GetParent(hwnd) } {
                let id = if vk == VK_RETURN.0 { ID_OK } else { ID_CANCEL };
                // SAFETY: Posts WM_COMMAND asynchronously to the live parent dialog HWND.
                let _ = unsafe { PostMessageW(Some(parent), WM_COMMAND, WPARAM(id), LPARAM(0)) };
                return LRESULT(0);
            }
        }
    }
    // SAFETY: Reads the original EDIT window procedure stored in GWLP_USERDATA during creation.
    let orig = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    // SAFETY: `orig` was returned by `SetWindowLongPtrW(GWLP_WNDPROC)` and is a valid WNDPROC.
    let proc: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(orig) };
    // SAFETY: Forwards the unhandled message to the original system EDIT procedure.
    unsafe { CallWindowProcW(proc, hwnd, message, wparam, lparam) }
}
