//! Transparent, Office-style draggable Win32 multiline `EDIT` input host for text annotations.
//!
//! Uses an owned layered `WS_POPUP` (`LWA_ALPHA = 1`, visually transparent yet hit-testable)
//! paired with Direct2D canvas rendering of the live text, selection, caret, and dashed border.
//! Native keyboard input, `Enter` commit, `Shift+Enter` newline, border dragging (`IDC_SIZEALL`),
//! and Chinese IME composition all work cleanly with zero background fill and zero redraw ghosting.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use pinlet_core::{
    geometry::{PhysPoint, ScreenRect},
    screen_annotate::{AnnotateColor, CanvasPoint, CanvasRect, ScreenAnnotateState, Viewport},
};
use windows::{
    core::{w, Result, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::{BeginPaint, EndPaint, GetStockObject, DEFAULT_GUI_FONT, PAINTSTRUCT},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus, VK_DELETE},
            WindowsAndMessaging::{
                CreateWindowExW, GetCursorPos, MoveWindow, SendMessageW, SetCursor,
                SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowPos,
                ShowWindow, ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN, HCURSOR, HMENU, HTCLIENT,
                LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOW,
                WINDOW_STYLE, WM_CAPTURECHANGED, WM_COMMAND, WM_ERASEBKGND, WM_KEYDOWN,
                WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
                WM_SETFONT, WM_TIMER, WNDCLASS_STYLES, WS_CHILD, WS_CLIPCHILDREN, WS_EX_LAYERED,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
            },
        },
    },
};

use crate::win_util::{
    lparam::{hiword, loword},
    raii::OwnedHwnd,
    wndclass::{WindowClass, WindowOptions, WindowProcedure},
};

use super::{
    screen_annotate_state::{
        clamp_dragged_popup_origin, compute_popup_layout, normalize_utf16_and_selection,
        AnnotateInputState, LiveTextEditorState, OwnedFont, PopupLayout, POPUP_PAD,
    },
    screen_annotate_text_edit::{
        install_edit_subclass, read_edit_selection, read_edit_utf16, ID_CANCEL_TEXT,
        ID_COMMIT_TEXT, ID_EDIT_CONTROL, ID_SYNC_TEXT,
    },
};

const TRANSPARENT_HIT_ALPHA: u8 = 1;
const ID_CARET_TIMER: usize = 3104;
const CARET_BLINK_MS: u32 = 530;
const EN_CHANGE_CODE: u16 = 0x0300;
const EM_GETLINECOUNT: u32 = 0x00BA;
const EM_SETMARGINS: u32 = 0x00D3;
const EC_LEFT_AND_RIGHT_MARGIN: usize = 0x0003;

static TEXT_POPUP_CLASS: WindowClass =
    WindowClass::new("Pinlet.AnnotateTextPopup", WNDCLASS_STYLES(0))
        .with_arrow_cursor()
        .with_capture_affinity();

pub(super) struct TextEditorPopup {
    _window: OwnedHwnd,
    owner: HWND,
    edit: HWND,
    _font: OwnedFont,
    origin_img: Rc<Cell<CanvasPoint>>,
    box_width_img: f32,
    color: AnnotateColor,
    font_size_img: f32,
}

impl TextEditorPopup {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn open(
        owner: HWND,
        monitor_bounds: ScreenRect,
        viewport: Viewport,
        color: AnnotateColor,
        font_size_img: f32,
        box_img: CanvasRect,
        sizeall_cursor: HCURSOR,
        input: Rc<RefCell<AnnotateInputState>>,
    ) -> Result<Self> {
        let layout = compute_popup_layout(monitor_bounds, &viewport, box_img, font_size_img);
        let edit_cell = Rc::new(Cell::new(HWND::default()));
        let origin_img = Rc::new(Cell::new(layout.origin_img));
        let zoom = viewport.zoom().max(1.0);

        let window = TEXT_POPUP_CLASS.create(
            WindowOptions {
                title: "",
                frame: layout.popup_frame,
                style: WS_POPUP | WS_CLIPCHILDREN,
                extended_style: WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                owner: Some(owner),
            },
            TextPopupProc {
                edit: Rc::clone(&edit_cell),
                input: Rc::clone(&input),
                origin_img: Rc::clone(&origin_img),
                viewport,
                drag_bounds: viewport.desktop_bounds(),
                sizeall_cursor,
                layout,
                current_edit_height: layout.edit_height,
                popup_left: layout.popup_frame.x,
                popup_top: layout.popup_frame.y,
                dragging: None,
            },
        )?;
        let hwnd = window
            .as_raw()
            .ok_or_else(windows::core::Error::from_thread)?;
        let owned_font = OwnedFont::segoe_ui_px(layout.font_height_px);
        let edit = create_child_edit(hwnd, &owned_font, layout.edit_width, layout.edit_height)?;
        edit_cell.set(edit);

        {
            let mut st = input.borrow_mut();
            st.live_text_editor = Some(LiveTextEditorState {
                origin_img: layout.origin_img,
                box_width_img: layout.box_width_img,
                box_height_img: (layout.edit_height as f32 / zoom).max(1.0),
                color,
                font_size_img,
                text: String::new(),
                sel_start_utf16: 0,
                sel_end_utf16: 0,
                caret_visible: true,
            });
            st.dirty = true;
        }

        Ok(Self {
            _window: window,
            owner,
            edit,
            _font: owned_font,
            origin_img,
            box_width_img: layout.box_width_img,
            color,
            font_size_img,
        })
    }

    pub(super) fn owner_hwnd(&self) -> HWND {
        self.owner
    }

    /// Reads the native `EDIT` buffer and commits a `TextNote` into `state` at its latest position.
    pub(super) fn commit_into(&self, state: &mut ScreenAnnotateState) -> bool {
        let text = String::from_utf16_lossy(&read_edit_utf16(self.edit));
        state.commit_text_note_with_style(
            self.origin_img.get(),
            self.box_width_img,
            text,
            self.color,
            self.font_size_img,
        )
    }
}

fn create_child_edit(hwnd: HWND, font: &OwnedFont, width: i32, height: i32) -> Result<HWND> {
    // SAFETY: Configures hit-testable transparent layered popup and creates a multiline EDIT
    // child control owned by the live popup HWND on this UI thread, then focuses it for IME.
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), TRANSPARENT_HIT_ALPHA, LWA_ALPHA);
        let module = GetModuleHandleW(PCWSTR::null())?;
        let font_handle = if !font.0.is_invalid() {
            font.0 .0 as usize
        } else {
            GetStockObject(DEFAULT_GUI_FONT).0 as usize
        };
        let style = WS_CHILD
            | WS_VISIBLE
            | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32);
        let edit = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            w!(""),
            style,
            POPUP_PAD,
            POPUP_PAD,
            width,
            height,
            Some(hwnd),
            Some(HMENU(ID_EDIT_CONTROL as *mut _)),
            Some(module.into()),
            None,
        )?;
        SendMessageW(edit, WM_SETFONT, Some(WPARAM(font_handle)), Some(LPARAM(1)));
        SendMessageW(
            edit,
            EM_SETMARGINS,
            Some(WPARAM(EC_LEFT_AND_RIGHT_MARGIN)),
            Some(LPARAM(0)),
        );
        install_edit_subclass(edit);
        let _ = SetTimer(Some(hwnd), ID_CARET_TIMER, CARET_BLINK_MS, None);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(edit));
        Ok(edit)
    }
}

struct TextPopupProc {
    edit: Rc<Cell<HWND>>,
    input: Rc<RefCell<AnnotateInputState>>,
    origin_img: Rc<Cell<CanvasPoint>>,
    viewport: Viewport,
    drag_bounds: ScreenRect,
    sizeall_cursor: HCURSOR,
    layout: PopupLayout,
    current_edit_height: i32,
    popup_left: i32,
    popup_top: i32,
    dragging: Option<(POINT, i32, i32)>,
}

impl TextPopupProc {
    fn maybe_grow_height(&mut self, popup: HWND) {
        let edit = self.edit.get();
        if edit.0.is_null() {
            return;
        }
        // SAFETY: Queries the live child EDIT control's wrapped line count on this UI thread.
        let lines = unsafe { SendMessageW(edit, EM_GETLINECOUNT, None, None).0.max(1) as i32 };
        let max_bottom =
            (self.drag_bounds.bottom() - 4).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        let max_edit_h = (max_bottom - self.popup_top - POPUP_PAD * 2).max(self.layout.edit_height);
        let lh = self.layout.line_height_px;
        let desired = (lines * lh + lh / 3).clamp(self.layout.edit_height, max_edit_h);
        if desired == self.current_edit_height {
            return;
        }
        self.current_edit_height = desired;
        let popup_w = self.layout.popup_frame.w as i32;
        // SAFETY: Resizes this live owned popup and its child EDIT control on the UI thread.
        unsafe {
            let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(popup, None, 0, 0, popup_w, desired + POPUP_PAD * 2, flags);
            let _ = MoveWindow(
                edit,
                POPUP_PAD,
                POPUP_PAD,
                self.layout.edit_width,
                desired,
                false,
            );
        }
    }

    fn sync_live_state(&mut self, popup: HWND) {
        self.maybe_grow_height(popup);
        let edit = self.edit.get();
        if edit.0.is_null() {
            return;
        }
        let raw = read_edit_utf16(edit);
        let (s0, s1) = read_edit_selection(edit);
        let (text, norm_start, norm_end) = normalize_utf16_and_selection(&raw, s0, s1);
        let box_h = (self.current_edit_height as f32 / self.viewport.zoom().max(1.0)).max(1.0);
        if let Ok(mut input) = self.input.try_borrow_mut() {
            if let Some(live) = &mut input.live_text_editor {
                live.text = text;
                live.sel_start_utf16 = norm_start;
                live.sel_end_utf16 = norm_end;
                live.box_height_img = box_h;
                live.caret_visible = true;
                input.dirty = true;
            }
        }
        // SAFETY: Resets caret blink timer on this live popup so caret stays solid while typing.
        let _ = unsafe { SetTimer(Some(popup), ID_CARET_TIMER, CARET_BLINK_MS, None) };
    }

    fn update_border_drag(&mut self, popup: HWND) {
        let Some((start_pt, start_x, start_y)) = self.dragging else {
            return;
        };
        let mut cursor = POINT::default();
        // SAFETY: Output POINT is writable on this Per-Monitor V2 UI thread.
        if unsafe { GetCursorPos(&mut cursor) }.is_err() {
            return;
        }
        let (new_x, new_y) = clamp_dragged_popup_origin(
            self.drag_bounds,
            start_x.saturating_add(cursor.x.saturating_sub(start_pt.x)),
            start_y.saturating_add(cursor.y.saturating_sub(start_pt.y)),
            self.layout.popup_frame.w as i32,
            self.current_edit_height + POPUP_PAD * 2,
        );
        if new_x == self.popup_left && new_y == self.popup_top {
            return;
        }
        self.popup_left = new_x;
        self.popup_top = new_y;
        // SAFETY: Moves this live popup window on the UI thread without changing size or z-order.
        let _ = unsafe {
            let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(popup, None, new_x, new_y, 0, 0, flags)
        };
        let origin = self
            .viewport
            .clamp_image_point(self.viewport.phys_to_image(PhysPoint {
                x: new_x + POPUP_PAD,
                y: new_y + POPUP_PAD,
            }));
        self.origin_img.set(origin);
        if let Ok(mut input) = self.input.try_borrow_mut() {
            if let Some(live) = &mut input.live_text_editor {
                live.origin_img = origin;
                input.dirty = true;
            }
        }
    }

    fn request_commit(&self) {
        if let Ok(mut input) = self.input.try_borrow_mut() {
            input.pending_text_commit = true;
            input.dirty = true;
        }
    }

    fn request_cancel(&self) {
        if let Ok(mut input) = self.input.try_borrow_mut() {
            input.pending_text_cancel = true;
            input.pending_text_commit = false;
            input.dirty = true;
        }
    }
}

impl WindowProcedure for TextPopupProc {
    fn message(
        &mut self,
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                // SAFETY: Validates the update region without filling any opaque backdrop.
                unsafe {
                    let _ = BeginPaint(window, &mut ps);
                    let _ = EndPaint(window, &ps);
                }
                Some(LRESULT(0))
            }
            WM_SETCURSOR
                if HWND(wparam.0 as *mut _) == window
                    && u32::from(loword(lparam.0 as usize)) == HTCLIENT =>
            {
                // SAFETY: Shared system IDC_SIZEALL cursor handle loaded before window creation.
                unsafe { SetCursor(Some(self.sizeall_cursor)) };
                Some(LRESULT(1))
            }
            WM_LBUTTONDOWN => {
                let mut pt = POINT::default();
                // SAFETY: Queries cursor pos, captures mouse, and sets move cursor on this live popup.
                unsafe {
                    if GetCursorPos(&mut pt).is_ok() {
                        self.dragging = Some((pt, self.popup_left, self.popup_top));
                        SetCapture(window);
                        SetCursor(Some(self.sizeall_cursor));
                    }
                }
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                self.update_border_drag(window);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let was_dragging = self.dragging.take().is_some();
                let edit = self.edit.get();
                // SAFETY: Releases popup drag capture and restores keyboard focus to live child EDIT.
                unsafe {
                    if was_dragging {
                        let _ = ReleaseCapture();
                    }
                    if !edit.0.is_null() {
                        let _ = SetFocus(Some(edit));
                    }
                }
                Some(LRESULT(0))
            }
            WM_CAPTURECHANGED => {
                self.dragging = None;
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                self.request_commit();
                Some(LRESULT(0))
            }
            WM_KEYDOWN if wparam.0 as u16 == VK_DELETE.0 => {
                if self.dragging.take().is_some() {
                    // SAFETY: Releases popup drag capture started on this UI thread.
                    let _ = unsafe { ReleaseCapture() };
                }
                self.request_cancel();
                Some(LRESULT(0))
            }
            WM_TIMER if wparam.0 == ID_CARET_TIMER => {
                if let Ok(mut input) = self.input.try_borrow_mut() {
                    if let Some(live) = &mut input.live_text_editor {
                        live.caret_visible = !live.caret_visible;
                        input.dirty = true;
                    }
                }
                Some(LRESULT(0))
            }
            WM_COMMAND => {
                let id = usize::from(loword(wparam.0));
                if id == ID_CANCEL_TEXT {
                    if self.dragging.take().is_some() {
                        // SAFETY: Releases popup drag capture started on this UI thread.
                        let _ = unsafe { ReleaseCapture() };
                    }
                    self.request_cancel();
                    return Some(LRESULT(0));
                }
                if id == ID_COMMIT_TEXT {
                    self.request_commit();
                    return Some(LRESULT(0));
                }
                if id == ID_SYNC_TEXT
                    || (id == ID_EDIT_CONTROL && hiword(wparam.0) == EN_CHANGE_CODE)
                {
                    self.sync_live_state(window);
                    return Some(LRESULT(0));
                }
                None
            }
            _ => None,
        }
    }
}
