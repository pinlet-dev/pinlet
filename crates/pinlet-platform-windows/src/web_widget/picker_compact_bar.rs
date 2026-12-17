//! Spotlight-style floating capsule search bar (`WidgetLauncherStyle::CompactBar`).
//!
//! Hosts a borderless DComp capsule (`WS_POPUP | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP`)
//! centered in the active monitor work area paired with an owned Win32 `EDIT` popup for
//! native text editing, clipboard paste, and Chinese IME input.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    sync::Arc,
};

use pinlet_core::{
    controller::{AppEvent, WebEvent},
    geometry::{PhysSize, ScreenRect},
    web::{resolve_launcher_input, WebUrl},
};
use pinlet_platform::{web::WebPickRequest, EventSink};
use pinlet_ui::PointF;
use windows::{
    core::{w, Error, Result, PCWSTR},
    Win32::{
        Foundation::{COLORREF, E_INVALIDARG, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            FillRect, GetStockObject, SetBkColor, SetTextColor, DEFAULT_GUI_FONT, HDC,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN},
            WindowsAndMessaging::{
                CallWindowProcW, CreateWindowExW, GetClientRect, GetParent, GetWindowLongPtrW,
                PostMessageW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
                ES_AUTOHSCROLL, GWLP_USERDATA, GWLP_WNDPROC, SW_HIDE, SW_SHOW, SW_SHOWNA,
                WA_INACTIVE, WM_ACTIVATE, WM_ACTIVATEAPP, WM_CHAR, WM_CLOSE, WM_COMMAND,
                WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_ERASEBKGND, WM_IME_ENDCOMPOSITION,
                WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_SETFONT,
                WNDCLASS_STYLES, WNDPROC, WS_CHILD, WS_CLIPCHILDREN, WS_EX_NOREDIRECTIONBITMAP,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
            },
        },
    },
};

use crate::{
    gfx::{GfxDevice, WindowSurface},
    runtime::dpi::dip_to_px,
    system::locale,
    win_util::{
        lparam::{get_x_lparam, get_y_lparam, loword},
        raii::OwnedHwnd,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
        wstr::to_wide_nul,
    },
};

use super::{
    focus,
    picker_address_bar::{read_edit_text, OwnedBrush, OwnedFont},
    picker_compact_render::{
        capsule_rect, render_capsule, submit_rect, BAR_HEIGHT_DIP, BAR_WIDTH_DIP, ICON_SIZE_DIP,
        SHADOW_PAD_DIP, SUBMIT_SIZE_DIP,
    },
};

const ID_SUBMIT: usize = 3001;
const ID_CANCEL: usize = 3002;
const EM_SETCUEBANNER: u32 = 0x1501;

const DARK_BG_REF: COLORREF = COLORREF(0x0025_201E); // #1E2025
const DARK_TEXT_REF: COLORREF = COLORREF(0x00F6_F4F3); // #F3F4F6
const LIGHT_BG_REF: COLORREF = COLORREF(0x00FC_FAFA); // #FAFAFC
const LIGHT_TEXT_REF: COLORREF = COLORREF(0x001F_1A18); // #181A1F

static CAPSULE_CLASS: WindowClass = WindowClass::new("PinletCompactLauncher", WNDCLASS_STYLES(0))
    .with_arrow_cursor()
    .with_capture_affinity();
static INPUT_CLASS: WindowClass =
    WindowClass::new("PinletCompactLauncherInput", WNDCLASS_STYLES(0))
        .with_arrow_cursor()
        .with_capture_affinity();

#[derive(Clone)]
pub(super) enum CompactBarAction {
    Submit(WebUrl),
    Cancel,
}

struct SharedState {
    capsule_hwnd: Cell<HWND>,
    input_hwnd: Cell<HWND>,
    edit_hwnd: Cell<HWND>,
    ready: Cell<bool>,
    composing: Cell<bool>,
    hover_submit: Cell<bool>,
    dirty: Cell<bool>,
    dark_mode: bool,
    accent: [u8; 3],
    scale: f32,
    bar_w_dip: f32,
    action: RefCell<Option<CompactBarAction>>,
    sink: Arc<dyn EventSink>,
}

impl SharedState {
    fn is_own_window(&self, hwnd: HWND) -> bool {
        !hwnd.0.is_null()
            && (hwnd == self.capsule_hwnd.get()
                || hwnd == self.input_hwnd.get()
                || hwnd == self.edit_hwnd.get())
    }

    fn post_action(&self, action: CompactBarAction) {
        let mut slot = self.action.borrow_mut();
        if slot.is_none() {
            *slot = Some(action);
            self.sink.send(AppEvent::Web(WebEvent::PlatformWork));
        }
    }

    fn submit_from_edit(&self) {
        let edit = self.edit_hwnd.get();
        if edit.0.is_null() {
            return;
        }
        let raw = read_edit_text(edit);
        if let Some(url) = resolve_launcher_input(&raw).and_then(|s| WebUrl::parse(&s).ok()) {
            self.post_action(CompactBarAction::Submit(url));
        } else {
            // SAFETY: Keeps keyboard focus in the live EDIT control when input is blank.
            let _ = unsafe { SetFocus(Some(edit)) };
        }
    }

    fn cancel_if_external(&self, activated: HWND) {
        if self.ready.get() && !self.composing.get() && !self.is_own_window(activated) {
            self.post_action(CompactBarAction::Cancel);
        }
    }
}

pub(super) struct CompactSearchBar {
    surface: WindowSurface,
    capsule: Rc<OwnedHwnd>,
    input_popup: OwnedHwnd,
    _font: OwnedFont,
    state: Rc<SharedState>,
}

impl CompactSearchBar {
    pub(super) fn open(req: &WebPickRequest, sink: Arc<dyn EventSink>) -> Result<Self> {
        let work = req.monitor.work_area;
        let dpi = req.monitor.dpi.max(96);
        let scale = (dpi as f32 / 96.0).max(0.5);
        let bar_w_dip = BAR_WIDTH_DIP.min((work.w as f32 / scale - 48.0).max(320.0));
        let total_w_px = dip_to_px(bar_w_dip + SHADOW_PAD_DIP * 2.0, dpi).max(64);
        let total_h_px = dip_to_px(BAR_HEIGHT_DIP + SHADOW_PAD_DIP * 2.0, dpi).max(48);
        let win_x = work
            .x
            .saturating_add(((work.w as i64 - total_w_px as i64) / 2) as i32);
        let win_y = work
            .y
            .saturating_add(((work.h as i64 - total_h_px as i64) / 2) as i32);
        let frame = ScreenRect::new(win_x, win_y, total_w_px, total_h_px);

        let state = Rc::new(SharedState {
            capsule_hwnd: Cell::new(HWND::default()),
            input_hwnd: Cell::new(HWND::default()),
            edit_hwnd: Cell::new(HWND::default()),
            ready: Cell::new(false),
            composing: Cell::new(false),
            hover_submit: Cell::new(false),
            dirty: Cell::new(false),
            dark_mode: req.dark_mode,
            accent: req.accent,
            scale,
            bar_w_dip,
            action: RefCell::new(None),
            sink,
        });

        let capsule = Rc::new(CAPSULE_CLASS.create(
            WindowOptions {
                title: locale::strings().picker_title,
                frame,
                style: WS_POPUP | WS_CLIPCHILDREN,
                extended_style: WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
                owner: None,
            },
            CapsuleProc {
                state: Rc::downgrade(&state),
            },
        )?);
        let capsule_hwnd = capsule
            .as_raw()
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        state.capsule_hwnd.set(capsule_hwnd);

        let gfx = GfxDevice::acquire()?;
        let mut surface = WindowSurface::new(
            Rc::clone(&capsule),
            gfx,
            PhysSize::new(total_w_px, total_h_px),
        )?;
        render_capsule(
            &mut surface,
            bar_w_dip,
            scale,
            req.dark_mode,
            req.accent,
            false,
        )?;

        let edit_left_dip = SHADOW_PAD_DIP + 11.0 + ICON_SIZE_DIP + 12.0;
        let edit_right_dip = SHADOW_PAD_DIP + bar_w_dip - 10.0 - SUBMIT_SIZE_DIP - 10.0;
        let edit_h_dip = 26.0;
        let edit_frame = ScreenRect::new(
            win_x + (edit_left_dip * scale).round() as i32,
            win_y + ((SHADOW_PAD_DIP + (BAR_HEIGHT_DIP - edit_h_dip) * 0.5) * scale).round() as i32,
            ((edit_right_dip - edit_left_dip).max(120.0) * scale)
                .round()
                .max(48.0) as u32,
            (edit_h_dip * scale).round().max(20.0) as u32,
        );

        let (bg_ref, text_ref) = if req.dark_mode {
            (DARK_BG_REF, DARK_TEXT_REF)
        } else {
            (LIGHT_BG_REF, LIGHT_TEXT_REF)
        };
        let input_popup = INPUT_CLASS.create(
            WindowOptions {
                title: "",
                frame: edit_frame,
                style: WS_POPUP | WS_CLIPCHILDREN,
                extended_style: WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                owner: Some(capsule_hwnd),
            },
            InputPopupProc {
                bg_brush: OwnedBrush::solid(bg_ref),
                bg_color: bg_ref,
                text_color: text_ref,
                state: Rc::downgrade(&state),
            },
        )?;
        let input_hwnd = input_popup
            .as_raw()
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        state.input_hwnd.set(input_hwnd);

        let font = OwnedFont::segoe_ui_dip(16.0, dpi);
        let cue = to_wide_nul(locale::strings().launcher_input_placeholder)?;
        let child_h = dip_to_px(22.0, dpi).min(edit_frame.h).max(18) as i32;
        let child_y = ((edit_frame.h as i32 - child_h) / 2).max(0);
        // SAFETY: Creates the standard Win32 EDIT child control inside the live owned popup.
        let edit_hwnd = unsafe {
            let module = GetModuleHandleW(PCWSTR::null())?;
            let font_handle = if !font.0.is_invalid() {
                font.0 .0 as usize
            } else {
                GetStockObject(DEFAULT_GUI_FONT).0 as usize
            };
            let edit = CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                w!(""),
                WS_CHILD
                    | WS_VISIBLE
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                child_y,
                edit_frame.w as i32,
                child_h,
                Some(input_hwnd),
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
            let prev = SetWindowLongPtrW(
                edit,
                GWLP_WNDPROC,
                compact_edit_subclass_proc as *const () as isize,
            );
            SetWindowLongPtrW(edit, GWLP_USERDATA, prev);
            edit
        };
        state.edit_hwnd.set(edit_hwnd);

        // SAFETY: Shows both owned top-most windows and focuses the input on this UI thread.
        unsafe {
            let _ = ShowWindow(capsule_hwnd, SW_SHOW);
            let _ = ShowWindow(input_hwnd, SW_SHOWNA);
        }
        let _ = focus::request_foreground(input_hwnd);
        // SAFETY: Explicitly focuses our newly created child EDIT control.
        unsafe {
            let _ = SetForegroundWindow(input_hwnd);
            let _ = SetFocus(Some(edit_hwnd));
        }
        state.ready.set(true);

        Ok(Self {
            surface,
            capsule,
            input_popup,
            _font: font,
            state,
        })
    }

    pub(super) fn poll(&mut self) -> Option<CompactBarAction> {
        if self.state.dirty.replace(false) {
            let _ = render_capsule(
                &mut self.surface,
                self.state.bar_w_dip,
                self.state.scale,
                self.state.dark_mode,
                self.state.accent,
                self.state.hover_submit.get(),
            );
        }
        self.state.action.borrow_mut().take()
    }

    pub(super) fn refresh_placeholder(&self) {
        let edit = self.state.edit_hwnd.get();
        if edit.0.is_null() {
            return;
        }
        if let Ok(cue) = to_wide_nul(locale::strings().launcher_input_placeholder) {
            // SAFETY: Sends cue-banner update to the live child EDIT control on this UI thread.
            unsafe {
                SendMessageW(
                    edit,
                    EM_SETCUEBANNER,
                    Some(WPARAM(1)),
                    Some(LPARAM(cue.as_ptr() as isize)),
                );
            }
        }
    }
}

impl Drop for CompactSearchBar {
    fn drop(&mut self) {
        self.state.ready.set(false);
        for hwnd in [self.input_popup.as_raw(), self.capsule.as_raw()]
            .into_iter()
            .flatten()
        {
            // SAFETY: Hides our owned windows before destruction so no ghost frame remains.
            let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
    }
}

struct CapsuleProc {
    state: Weak<SharedState>,
}

impl WindowProcedure for CapsuleProc {
    fn message(
        &mut self,
        _window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        let state = self.state.upgrade()?;
        match message {
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_CLOSE => {
                state.post_action(CompactBarAction::Cancel);
                Some(LRESULT(0))
            }
            WM_ACTIVATE => {
                if u32::from(loword(wparam.0)) == WA_INACTIVE {
                    state.cancel_if_external(HWND(lparam.0 as *mut _));
                }
                None
            }
            WM_ACTIVATEAPP => {
                if wparam.0 == 0 {
                    state.cancel_if_external(HWND::default());
                }
                None
            }
            WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
                state.post_action(CompactBarAction::Cancel);
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                let pt = PointF::new(
                    get_x_lparam(lparam) as f32 / state.scale,
                    get_y_lparam(lparam) as f32 / state.scale,
                );
                let over = submit_rect(state.bar_w_dip).contains(pt);
                if state.hover_submit.replace(over) != over {
                    state.dirty.set(true);
                    state.sink.send(AppEvent::Web(WebEvent::PlatformWork));
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let pt = PointF::new(
                    get_x_lparam(lparam) as f32 / state.scale,
                    get_y_lparam(lparam) as f32 / state.scale,
                );
                if submit_rect(state.bar_w_dip).contains(pt) {
                    state.submit_from_edit();
                } else if capsule_rect(state.bar_w_dip).contains(pt) {
                    let (input_hwnd, edit_hwnd) = (state.input_hwnd.get(), state.edit_hwnd.get());
                    // SAFETY: Re-focuses our live owned EDIT control on click inside capsule.
                    unsafe {
                        let _ = SetForegroundWindow(input_hwnd);
                        let _ = SetFocus(Some(edit_hwnd));
                    }
                } else {
                    state.post_action(CompactBarAction::Cancel);
                }
                Some(LRESULT(0))
            }
            _ => None,
        }
    }
}

struct InputPopupProc {
    bg_brush: OwnedBrush,
    bg_color: COLORREF,
    text_color: COLORREF,
    state: Weak<SharedState>,
}

impl WindowProcedure for InputPopupProc {
    fn message(
        &mut self,
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        let state = self.state.upgrade()?;
        match message {
            WM_ERASEBKGND if !self.bg_brush.0.is_invalid() => {
                let hdc = HDC(wparam.0 as *mut _);
                let mut rect = RECT::default();
                // SAFETY: Fills this popup's client rect with our owned background brush.
                unsafe {
                    if GetClientRect(window, &mut rect).is_ok() {
                        FillRect(hdc, &rect, self.bg_brush.0);
                    }
                }
                Some(LRESULT(1))
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC if !self.bg_brush.0.is_invalid() => {
                let hdc = HDC(wparam.0 as *mut _);
                // SAFETY: Configures foreground/background colors on the EDIT paint DC.
                unsafe {
                    SetTextColor(hdc, self.text_color);
                    SetBkColor(hdc, self.bg_color);
                }
                Some(LRESULT(self.bg_brush.0 .0 as isize))
            }
            WM_ACTIVATE => {
                if u32::from(loword(wparam.0)) == WA_INACTIVE {
                    state.cancel_if_external(HWND(lparam.0 as *mut _));
                }
                None
            }
            WM_ACTIVATEAPP => {
                if wparam.0 == 0 {
                    state.cancel_if_external(HWND::default());
                }
                None
            }
            WM_IME_STARTCOMPOSITION | WM_IME_ENDCOMPOSITION => {
                state.composing.set(message == WM_IME_STARTCOMPOSITION);
                None
            }
            WM_COMMAND => {
                let id = usize::from(loword(wparam.0));
                if id == ID_SUBMIT {
                    state.submit_from_edit();
                    return Some(LRESULT(0));
                }
                if id == ID_CANCEL {
                    state.post_action(CompactBarAction::Cancel);
                    return Some(LRESULT(0));
                }
                None
            }
            _ => None,
        }
    }
}

unsafe extern "system" fn compact_edit_subclass_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_IME_STARTCOMPOSITION | WM_IME_ENDCOMPOSITION => {
            // SAFETY: Forwards IME composition state to the live owned parent popup.
            if let Ok(parent) = unsafe { GetParent(hwnd) } {
                // SAFETY: Posts notification asynchronously to our live parent popup.
                let _ = unsafe { PostMessageW(Some(parent), message, wparam, lparam) };
            }
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_RETURN.0 || vk == VK_ESCAPE.0 {
                // SAFETY: Reads parent HWND of the live subclassed EDIT control on the UI thread.
                if let Ok(parent) = unsafe { GetParent(hwnd) } {
                    let id = if vk == VK_RETURN.0 {
                        ID_SUBMIT
                    } else {
                        ID_CANCEL
                    };
                    // SAFETY: Posts WM_COMMAND asynchronously to our live parent popup.
                    let _ =
                        unsafe { PostMessageW(Some(parent), WM_COMMAND, WPARAM(id), LPARAM(0)) };
                    return LRESULT(0);
                }
            }
        }
        WM_CHAR if wparam.0 == usize::from(VK_RETURN.0) || wparam.0 == usize::from(VK_ESCAPE.0) => {
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: Reads the original EDIT window procedure stored during creation.
    let orig = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    // SAFETY: `orig` was returned by `SetWindowLongPtrW(GWLP_WNDPROC)` and is a valid WNDPROC.
    let proc: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(orig) };
    // SAFETY: Forwards unhandled messages to the original system EDIT procedure.
    unsafe { CallWindowProcW(proc, hwnd, message, wparam, lparam) }
}
