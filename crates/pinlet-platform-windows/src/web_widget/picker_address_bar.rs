//! Native Win32 address-bar popup owned by the built-in web preview window (`PickerWindow`).
//!
//! Uses a standard Win32 `EDIT` control inside a borderless owned popup so DirectComposition
//! on `PickerWindow` (`WS_EX_NOREDIRECTIONBITMAP`) stays flicker-free while the address bar
//! supports full native text editing, clipboard paste, and Chinese IME.

use std::{cell::RefCell, rc::Weak, sync::Arc};

use pinlet_core::{
    controller::{AppEvent, ToastKind, WebEvent},
    geometry::ScreenRect,
    i18n::NoticeText,
    web::{resolve_launcher_input, WebUrl},
};
use pinlet_platform::EventSink;
use windows::{
    core::{w, Result, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            CreateFontW, CreateSolidBrush, DeleteObject, FillRect, GetStockObject, SetBkColor,
            SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
            DEFAULT_GUI_FONT, DEFAULT_PITCH, FF_SWISS, FW_NORMAL, HBRUSH, HDC, HFONT, HGDIOBJ,
            OUT_DEFAULT_PRECIS,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{GetFocus, SetFocus, VK_ESCAPE, VK_RETURN},
            WindowsAndMessaging::{
                CallWindowProcW, CreateWindowExW, GetClientRect, GetParent, GetWindowLongPtrW,
                GetWindowTextW, PostMessageW, SendMessageW, SetWindowLongPtrW, SetWindowTextW,
                ShowWindow, ES_AUTOHSCROLL, GWLP_USERDATA, GWLP_WNDPROC, SW_HIDE, SW_SHOWNA,
                WM_CHAR, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_ERASEBKGND, WM_KEYDOWN,
                WM_SETFONT, WNDCLASS_STYLES, WNDPROC, WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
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
        set_window_always_on_top,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
        wstr::to_wide_nul,
    },
};

use super::web_picker_window::{PickerAction, PickerView};

const ID_SUBMIT: usize = 2001;
const ID_CANCEL: usize = 2002;
const EM_SETCUEBANNER: u32 = 0x1501;
/// `#2B2D31` in Win32 `0x00BBGGRR` COLORREF format.
const DARK_BG_COLOR: COLORREF = COLORREF(0x0031_2D2B);
/// `#F2F3F5` in Win32 `0x00BBGGRR` COLORREF format.
const DARK_TEXT_COLOR: COLORREF = COLORREF(0x00F5_F3F2);

static ADDRESS_BAR_CLASS: WindowClass =
    WindowClass::new("PinletPickerAddressBar", WNDCLASS_STYLES(0))
        .with_arrow_cursor()
        .with_capture_affinity();

pub(super) struct OwnedBrush(pub(super) HBRUSH);

impl OwnedBrush {
    pub(super) fn solid(color: COLORREF) -> Self {
        // SAFETY: CreateSolidBrush takes a plain COLORREF and returns an owned GDI brush.
        Self(unsafe { CreateSolidBrush(color) })
    }
}

impl Drop for OwnedBrush {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Releases the GDI brush owned exclusively by this wrapper.
            let _ = unsafe { DeleteObject(HGDIOBJ(self.0 .0)) };
        }
    }
}

pub(super) struct OwnedFont(pub(super) HFONT);

impl OwnedFont {
    pub(super) fn segoe_ui_dip(size_dip: f32, dpi: u32) -> Self {
        let height = -(dip_to_px(size_dip, dpi).max(12) as i32);
        // SAFETY: CreateFontW reads only the static wide literal and returns an owned GDI font.
        let font = unsafe {
            CreateFontW(
                height,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                u32::from(FF_SWISS.0) | u32::from(DEFAULT_PITCH.0),
                w!("Segoe UI"),
            )
        };
        Self(font)
    }

    fn segoe_ui(dpi: u32) -> Self {
        Self::segoe_ui_dip(13.5, dpi)
    }
}

impl Drop for OwnedFont {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Releases the GDI font owned exclusively by this wrapper.
            let _ = unsafe { DeleteObject(HGDIOBJ(self.0 .0)) };
        }
    }
}

pub(super) struct AddressBarConfig<'a> {
    pub(super) owner: HWND,
    pub(super) frame: ScreenRect,
    pub(super) dpi: u32,
    pub(super) initial_url: Option<&'a str>,
    pub(super) initially_visible: bool,
    pub(super) always_on_top: bool,
}

pub(super) struct PickerAddressBar {
    window: OwnedHwnd,
    edit: HWND,
    _font: OwnedFont,
}

impl PickerAddressBar {
    pub(super) fn create(
        cfg: AddressBarConfig<'_>,
        view: Weak<RefCell<PickerView>>,
        sink: Arc<dyn EventSink>,
    ) -> Result<Self> {
        let AddressBarConfig {
            owner,
            frame,
            dpi,
            initial_url,
            initially_visible,
            always_on_top,
        } = cfg;
        let edit_cell = std::rc::Rc::new(std::cell::Cell::new(HWND::default()));
        let bg_brush = OwnedBrush::solid(DARK_BG_COLOR);
        let mut extended_style = WS_EX_TOOLWINDOW;
        if always_on_top {
            extended_style |= WS_EX_TOPMOST;
        }
        let window = ADDRESS_BAR_CLASS.create(
            WindowOptions {
                title: "",
                frame,
                style: WS_POPUP | WS_CLIPCHILDREN,
                extended_style,
                owner: Some(owner),
            },
            AddressBarProc {
                edit: std::rc::Rc::clone(&edit_cell),
                bg_brush,
                view,
                sink,
            },
        )?;
        let hwnd = window
            .as_raw()
            .ok_or_else(windows::core::Error::from_thread)?;
        let initial = to_wide_nul(initial_url.unwrap_or(""))?;
        let cue = to_wide_nul(locale::strings().launcher_input_placeholder)?;
        let owned_font = OwnedFont::segoe_ui(dpi);
        let edit_h = dip_to_px(18.0, dpi).min(frame.h).max(16) as i32;
        let edit_y = ((frame.h as i32 - edit_h) / 2).max(0);
        // SAFETY: Creates a standard Win32 EDIT child control owned by the live address-bar HWND.
        let edit = unsafe {
            let module = GetModuleHandleW(PCWSTR::null())?;
            let font_handle = if !owned_font.0.is_invalid() {
                owned_font.0 .0 as usize
            } else {
                GetStockObject(DEFAULT_GUI_FONT).0 as usize
            };
            let edit = CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                PCWSTR(initial.as_ptr()),
                WS_CHILD
                    | WS_VISIBLE
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                2,
                edit_y,
                (frame.w as i32 - 4).max(16),
                edit_h,
                Some(hwnd),
                None,
                Some(module.into()),
                None,
            )?;
            SendMessageW(edit, WM_SETFONT, Some(WPARAM(font_handle)), Some(LPARAM(1)));
            SendMessageW(
                edit,
                EM_SETCUEBANNER,
                Some(WPARAM(1)),
                Some(LPARAM(cue.as_ptr() as isize)),
            );
            let prev_proc =
                SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_subclass_proc as *const () as isize);
            SetWindowLongPtrW(edit, GWLP_USERDATA, prev_proc);
            if initially_visible {
                let _ = ShowWindow(hwnd, SW_SHOWNA);
            }
            edit
        };
        edit_cell.set(edit);
        Ok(Self {
            window,
            edit,
            _font: owned_font,
        })
    }

    pub(super) fn set_text(&self, url: &str) {
        // SAFETY: Checks focus and updates the live child EDIT control without stealing typing.
        unsafe {
            if GetFocus() == self.edit {
                return;
            }
            if let Ok(wide) = to_wide_nul(url) {
                let _ = SetWindowTextW(self.edit, PCWSTR(wide.as_ptr()));
            }
        }
    }

    pub(super) fn set_visible(&self, visible: bool) {
        if let Some(hwnd) = self.window.as_raw() {
            // SAFETY: Shows or hides our owned popup on the UI thread without activating it.
            let _ = unsafe { ShowWindow(hwnd, if visible { SW_SHOWNA } else { SW_HIDE }) };
        }
    }

    pub(super) fn set_always_on_top(&self, always_on_top: bool) -> Result<()> {
        if let Some(hwnd) = self.window.as_raw() {
            set_window_always_on_top(hwnd, always_on_top)?;
        }
        Ok(())
    }

    pub(super) fn refresh_placeholder(&self) {
        if let Ok(cue) = to_wide_nul(locale::strings().launcher_input_placeholder) {
            // SAFETY: Sends standard cue-banner update to the live child EDIT control.
            unsafe {
                SendMessageW(
                    self.edit,
                    EM_SETCUEBANNER,
                    Some(WPARAM(1)),
                    Some(LPARAM(cue.as_ptr() as isize)),
                );
            }
        }
    }
}

struct AddressBarProc {
    edit: std::rc::Rc<std::cell::Cell<HWND>>,
    bg_brush: OwnedBrush,
    view: Weak<RefCell<PickerView>>,
    sink: Arc<dyn EventSink>,
}

impl AddressBarProc {
    fn submit(&self) {
        let edit = self.edit.get();
        if edit.0.is_null() {
            return;
        }
        let raw = read_edit_text(edit);
        if let Some(url) = resolve_launcher_input(&raw).and_then(|s| WebUrl::parse(&s).ok()) {
            if let Some(view) = self.view.upgrade() {
                if let Ok(mut view) = view.try_borrow_mut() {
                    view.action = Some(PickerAction::NavigateUrl(url));
                    self.sink.send(AppEvent::Web(WebEvent::PlatformWork));
                }
            }
        } else {
            self.sink.send(AppEvent::Web(WebEvent::LocalizedNotice {
                kind: ToastKind::Warn,
                message: NoticeText::CopyHttpAddress,
            }));
            // SAFETY: Keeps focus in the edit control so the user can fix the URL.
            let _ = unsafe { SetFocus(Some(edit)) };
        }
    }

    fn cancel(&self) {
        if let Some(view) = self.view.upgrade() {
            if let Ok(mut view) = view.try_borrow_mut() {
                view.action = Some(PickerAction::Cancel);
                self.sink.send(AppEvent::Web(WebEvent::PlatformWork));
            }
        }
    }
}

impl WindowProcedure for AddressBarProc {
    fn message(
        &mut self,
        window: HWND,
        message: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_ERASEBKGND if !self.bg_brush.0.is_invalid() => {
                let hdc = HDC(wparam.0 as *mut _);
                let mut rect = RECT::default();
                // SAFETY: Fills this live popup's client rect with our owned dark background brush.
                unsafe {
                    if GetClientRect(window, &mut rect).is_ok() {
                        FillRect(hdc, &rect, self.bg_brush.0);
                    }
                }
                return Some(LRESULT(1));
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC if !self.bg_brush.0.is_invalid() => {
                let hdc = HDC(wparam.0 as *mut _);
                // SAFETY: Configures foreground/background colors on the EDIT control's paint DC
                // and returns our owned solid dark brush, which outlives the window.
                unsafe {
                    SetTextColor(hdc, DARK_TEXT_COLOR);
                    SetBkColor(hdc, DARK_BG_COLOR);
                }
                return Some(LRESULT(self.bg_brush.0 .0 as isize));
            }
            WM_COMMAND => {
                let id = usize::from(loword(wparam.0));
                if id == ID_SUBMIT {
                    self.submit();
                    return Some(LRESULT(0));
                }
                if id == ID_CANCEL {
                    self.cancel();
                    return Some(LRESULT(0));
                }
            }
            _ => {}
        }
        None
    }
}

pub(super) fn read_edit_text(edit: HWND) -> String {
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
                let id = if vk == VK_RETURN.0 {
                    ID_SUBMIT
                } else {
                    ID_CANCEL
                };
                // SAFETY: Posts WM_COMMAND asynchronously to our live parent HWND.
                let _ = unsafe { PostMessageW(Some(parent), WM_COMMAND, WPARAM(id), LPARAM(0)) };
                return LRESULT(0);
            }
        }
    }
    if message == WM_CHAR
        && (wparam.0 == usize::from(VK_RETURN.0) || wparam.0 == usize::from(VK_ESCAPE.0))
    {
        return LRESULT(0);
    }
    // SAFETY: Reads the original EDIT window procedure stored during creation.
    let orig = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    // SAFETY: `orig` was returned by `SetWindowLongPtrW(GWLP_WNDPROC)` and is a valid WNDPROC.
    let proc: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(orig) };
    // SAFETY: Forwards the unhandled message to the original system EDIT procedure.
    unsafe { CallWindowProcW(proc, hwnd, message, wparam, lparam) }
}
