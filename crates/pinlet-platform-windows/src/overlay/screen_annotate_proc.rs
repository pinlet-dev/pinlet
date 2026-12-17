//! Win32 message procedure for the static screen magnify & annotation overlay.

use std::{cell::RefCell, rc::Rc};

use pinlet_core::{
    geometry::{MonitorInfo, PhysPoint},
    screen_annotate::AnnotationTool,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{
            GetKeyState, ReleaseCapture, SetCapture, VIRTUAL_KEY, VK_CONTROL, VK_DELETE, VK_ESCAPE,
            VK_MENU, VK_SHIFT, VK_SPACE,
        },
        WindowsAndMessaging::{
            SetCursor, HCURSOR, WM_CAPTURECHANGED, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED,
            WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
            WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_RBUTTONDOWN, WM_RBUTTONUP,
            WM_SETCURSOR, WM_SYSKEYDOWN, WM_SYSKEYUP,
        },
    },
};

use crate::win_util::{
    lparam::{get_x_lparam, get_y_lparam, hiword},
    wndclass::WindowProcedure,
};

use super::screen_annotate_state::{
    AnnotateCursors, AnnotateEnd, AnnotateInputState, DragMode, PendingTextOpen,
    MOVE_HIT_TOLERANCE_PX,
};

const VK_C: usize = 0x43;
const VK_Z: usize = 0x5A;
const ZOOM_STEP_PER_NOTCH: f32 = 1.2;

pub(super) struct AnnotateProcedure {
    pub monitor: MonitorInfo,
    pub input: Rc<RefCell<AnnotateInputState>>,
    pub cursors: AnnotateCursors,
}

impl AnnotateProcedure {
    fn client_to_phys(&self, lparam: LPARAM) -> PhysPoint {
        PhysPoint {
            x: self.monitor.bounds.x.saturating_add(get_x_lparam(lparam)),
            y: self.monitor.bounds.y.saturating_add(get_y_lparam(lparam)),
        }
    }

    fn cancel(&self) {
        let mut input = self.input.borrow_mut();
        if input.shown {
            input.end.get_or_insert(AnnotateEnd::Cancelled);
        }
    }

    fn current_cursor(&self, input: &AnnotateInputState) -> HCURSOR {
        input.resolve_cursor(self.cursors)
    }

    fn apply_cursor(&self, cursor: HCURSOR) {
        // SAFETY: All cursors are shared system-owned handles loaded before window creation.
        unsafe { SetCursor(Some(cursor)) };
    }

    fn on_wheel(&self, wparam: WPARAM, lparam: LPARAM) {
        let delta = hiword(wparam.0) as i16;
        if delta == 0 {
            return;
        }
        // WM_MOUSEWHEEL lParam is already in virtual-desktop physical screen coordinates.
        let anchor = PhysPoint {
            x: get_x_lparam(lparam),
            y: get_y_lparam(lparam),
        };
        let factor = ZOOM_STEP_PER_NOTCH.powf(f32::from(delta) / 120.0);
        let cursor = {
            let mut input = self.input.borrow_mut();
            if input.end.is_some() {
                return;
            }
            input.last_cursor_phys = Some(anchor);
            if input.text_editor_active {
                input.pending_text_commit = true;
                input.dirty = true;
            }
            if input.state.zoom_at_phys(anchor, factor) {
                input.refresh_hover();
                input.dirty = true;
            } else if input.state.is_color_picker_active() {
                input.dirty = true;
            }
            matches!(
                input.state.tool(),
                AnnotationTool::Move | AnnotationTool::Text
            )
            .then(|| self.current_cursor(&input))
        };
        if let Some(cursor) = cursor {
            self.apply_cursor(cursor);
        }
    }

    fn on_left_down(&self, window: HWND, phys: PhysPoint) {
        let (capture, cursor) = {
            let mut input = self.input.borrow_mut();
            if input.end.is_some() {
                return;
            }
            input.last_cursor_phys = Some(phys);
            input.space_down = key_down(VK_SPACE);
            input.alt_down = key_down(VK_MENU);
            input.shift_down = key_down(VK_SHIFT);
            if input.text_editor_active {
                input.pending_text_commit = true;
                input.dirty = true;
                if input.space_down {
                    input.clear_hover();
                    let screen = input.state.viewport().phys_to_screen(phys);
                    input.drag = DragMode::Panning { last: screen };
                    (true, self.current_cursor(&input))
                } else {
                    (false, self.current_cursor(&input))
                }
            } else if input.space_down {
                if input.clear_hover() {
                    input.dirty = true;
                }
                let screen = input.state.viewport().phys_to_screen(phys);
                input.drag = DragMode::Panning { last: screen };
                (true, self.current_cursor(&input))
            } else if input.ocr_active() {
                input.clear_hover();
                let screen = input.state.viewport().phys_to_screen(phys);
                let img = input.state.viewport().screen_to_image(screen);
                input.ocr.begin_drag(img.x, img.y, screen.x, screen.y);
                input.drag = DragMode::OcrSelect;
                input.dirty = true;
                (true, self.current_cursor(&input))
            } else if input.state.is_color_picker_active() {
                input.pick_color_and_exit(window);
                (false, self.current_cursor(&input))
            } else if input.state.tool() == AnnotationTool::Move {
                let had_selection = input.state.selected_item_index().is_some();
                if let Some(index) = input.state.begin_move_phys(phys, MOVE_HIT_TOLERANCE_PX) {
                    input.ocr.clear_selection();
                    input.ocr.clear_hover();
                    input.drag = DragMode::Moving;
                    input.hovered_item = Some(index);
                    input.dirty = true;
                    (true, self.current_cursor(&input))
                } else {
                    let cleared_ocr = input.ocr.clear_selection();
                    if input.clear_hover() || had_selection || cleared_ocr {
                        input.dirty = true;
                    }
                    (false, self.current_cursor(&input))
                }
            } else if input.state.tool() == AnnotationTool::Text {
                input.ocr.clear_selection();
                if let Some(index) = input
                    .state
                    .begin_move_text_note_phys(phys, MOVE_HIT_TOLERANCE_PX)
                {
                    input.drag = DragMode::Moving;
                    input.hovered_item = Some(index);
                    input.dirty = true;
                    (true, self.current_cursor(&input))
                } else {
                    input.clear_hover();
                    input.drag = DragMode::Drawing;
                    input.state.begin_annotation_phys(phys);
                    input.dirty = true;
                    (true, self.current_cursor(&input))
                }
            } else {
                input.ocr.clear_selection();
                input.clear_hover();
                input.drag = DragMode::Drawing;
                input.state.begin_annotation_phys(phys);
                input.dirty = true;
                (true, self.current_cursor(&input))
            }
        };
        self.apply_cursor(cursor);
        if capture {
            // SAFETY: This live overlay window received the pointer press on its owner thread.
            unsafe { SetCapture(window) };
        }
    }

    fn on_middle_down(&self, window: HWND, phys: PhysPoint) {
        let cursor = {
            let mut input = self.input.borrow_mut();
            if input.end.is_some() {
                return;
            }
            input.last_cursor_phys = Some(phys);
            if input.text_editor_active {
                input.pending_text_commit = true;
                input.dirty = true;
            }
            input.cancel_active_drag();
            if input.clear_hover() {
                input.dirty = true;
            }
            let screen = input.state.viewport().phys_to_screen(phys);
            input.drag = DragMode::Panning { last: screen };
            self.current_cursor(&input)
        };
        self.apply_cursor(cursor);
        // SAFETY: This live overlay window received the middle-button press on its owner thread.
        unsafe { SetCapture(window) };
    }

    fn on_mouse_move(&self, phys: PhysPoint) {
        let cursor_update = {
            let mut input = self.input.borrow_mut();
            if input.end.is_some() {
                return;
            }
            input.last_cursor_phys = Some(phys);
            match input.drag {
                DragMode::Panning { last } => {
                    let current = input.state.viewport().phys_to_screen(phys);
                    let dx = current.x - last.x;
                    let dy = current.y - last.y;
                    input.drag = DragMode::Panning { last: current };
                    if input.state.pan_by(dx, dy) {
                        input.dirty = true;
                    }
                    None
                }
                DragMode::Drawing => {
                    if input.state.update_annotation_phys(phys) {
                        input.dirty = true;
                    }
                    None
                }
                DragMode::Moving => {
                    if input.state.update_move_phys(phys) {
                        input.dirty = true;
                    }
                    None
                }
                DragMode::OcrSelect => {
                    let screen = input.state.viewport().phys_to_screen(phys);
                    let img = input.state.viewport().screen_to_image(screen);
                    if input.ocr.update_drag(img.x, img.y, screen.x, screen.y) {
                        input.dirty = true;
                    }
                    Some(self.current_cursor(&input))
                }
                DragMode::None => {
                    input.alt_down = key_down(VK_MENU);
                    input.shift_down = key_down(VK_SHIFT);
                    let changed = input.refresh_hover();
                    if changed
                        || input.state.is_color_picker_active()
                        || input.state.tool() == AnnotationTool::Eraser
                    {
                        input.dirty = true;
                    }
                    (changed
                        || input.ocr_active()
                        || matches!(
                            input.state.tool(),
                            AnnotationTool::Move | AnnotationTool::Text
                        ))
                    .then(|| self.current_cursor(&input))
                }
            }
        };
        if let Some(cursor) = cursor_update {
            self.apply_cursor(cursor);
        }
    }

    fn finish_drag(&self, window: HWND, open_text_on_release: bool) {
        let (release, cursor) = {
            let mut input = self.input.borrow_mut();
            let prev = std::mem::replace(&mut input.drag, DragMode::None);
            match prev {
                DragMode::Drawing => {
                    if open_text_on_release && input.state.active_text_draft().is_some() {
                        if let Some(box_img) = input.state.finish_text_box_drag() {
                            input.pending_text_open = Some(PendingTextOpen {
                                monitor_bounds: self.monitor.bounds,
                                owner: window,
                                box_img,
                            });
                        }
                    } else {
                        input.state.finish_annotation();
                    }
                    input.dirty = true;
                    (true, self.current_cursor(&input))
                }
                DragMode::Moving => {
                    input.state.finish_move();
                    input.refresh_hover();
                    input.dirty = true;
                    (true, self.current_cursor(&input))
                }
                DragMode::OcrSelect => {
                    input.alt_down = key_down(VK_MENU);
                    input.shift_down = key_down(VK_SHIFT);
                    input.ocr.finish_drag(window);
                    input.refresh_hover();
                    input.dirty = true;
                    (true, self.current_cursor(&input))
                }
                DragMode::Panning { .. } => {
                    if input.refresh_hover() {
                        input.dirty = true;
                    }
                    (true, self.current_cursor(&input))
                }
                DragMode::None => (false, self.current_cursor(&input)),
            }
        };
        if release {
            // SAFETY: Releases the mouse capture set by this UI thread for the completed drag.
            let _ = unsafe { ReleaseCapture() };
            self.apply_cursor(cursor);
        }
    }

    fn on_right_up(&self, window: HWND, phys: PhysPoint) {
        self.finish_drag(window, false);
        let mut input = self.input.borrow_mut();
        if input.end.is_none() {
            if input.text_editor_active {
                input.pending_text_commit = true;
                input.dirty = true;
            }
            input.pending_menu = Some((self.monitor.id, window, phys));
        }
    }

    fn on_delete_key(&self) {
        let (release_capture, cursor) = {
            let mut input = self.input.borrow_mut();
            if input.end.is_some() {
                return;
            }
            if input.text_editor_active {
                input.pending_text_cancel = true;
                input.pending_text_commit = false;
                input.dirty = true;
                (false, None)
            } else if input.state.cancel_text_draft() {
                let release = matches!(input.drag, DragMode::Drawing);
                if release {
                    input.drag = DragMode::None;
                }
                input.refresh_hover();
                input.dirty = true;
                (release, Some(self.current_cursor(&input)))
            } else if input.state.delete_selected_text_box() {
                let release = matches!(input.drag, DragMode::Moving);
                if release {
                    input.drag = DragMode::None;
                }
                input.refresh_hover();
                input.dirty = true;
                (release, Some(self.current_cursor(&input)))
            } else {
                (false, None)
            }
        };
        if release_capture {
            // SAFETY: Releases mouse capture held by the cancelled drag on this UI thread.
            let _ = unsafe { ReleaseCapture() };
        }
        if let Some(cursor) = cursor {
            self.apply_cursor(cursor);
        }
    }

    fn on_key_down(&self, window: HWND, wparam: WPARAM) {
        let vk = wparam.0;
        if vk == usize::from(VK_DELETE.0) {
            self.on_delete_key();
            return;
        }
        if vk == usize::from(VK_ESCAPE.0) {
            let ended_text = {
                let mut input = self.input.borrow_mut();
                if input.text_editor_active {
                    input.pending_text_commit = true;
                    input.dirty = true;
                    true
                } else {
                    false
                }
            };
            if !ended_text {
                self.cancel();
            }
            return;
        }
        if vk == usize::from(VK_MENU.0) || vk == usize::from(VK_SHIFT.0) {
            self.on_modifier_change();
            return;
        }
        if vk == usize::from(VK_SPACE.0) {
            let cursor = {
                let mut input = self.input.borrow_mut();
                input.space_down = true;
                if input.clear_hover() || input.state.is_color_picker_active() {
                    input.dirty = true;
                }
                self.current_cursor(&input)
            };
            self.apply_cursor(cursor);
            return;
        }
        if key_down(VK_CONTROL) {
            if vk == VK_Z {
                let (release_capture, cursor) = {
                    let mut input = self.input.borrow_mut();
                    let was_active = matches!(input.drag, DragMode::Drawing | DragMode::Moving);
                    if was_active {
                        input.drag = DragMode::None;
                    }
                    if input.state.undo() {
                        input.refresh_hover();
                        input.dirty = true;
                    }
                    (was_active, self.current_cursor(&input))
                };
                if release_capture {
                    // SAFETY: Releases mouse capture held by the cancelled in-progress drag.
                    let _ = unsafe { ReleaseCapture() };
                }
                self.apply_cursor(cursor);
            } else if vk == VK_C {
                self.input
                    .borrow_mut()
                    .handle_ctrl_c(window, self.monitor.id);
            }
        }
    }

    fn on_modifier_change(&self) {
        let cursor = {
            let mut input = self.input.borrow_mut();
            let was_active = input.ocr_active();
            input.alt_down = key_down(VK_MENU);
            input.shift_down = key_down(VK_SHIFT);
            let hover_changed = input.refresh_hover();
            if hover_changed
                || (was_active != input.ocr_active() && input.state.is_color_picker_active())
            {
                input.dirty = true;
            }
            self.current_cursor(&input)
        };
        self.apply_cursor(cursor);
    }

    fn on_key_up(&self, wparam: WPARAM) {
        let vk = wparam.0;
        if vk == usize::from(VK_MENU.0) || vk == usize::from(VK_SHIFT.0) {
            self.on_modifier_change();
            return;
        }
        if vk == usize::from(VK_SPACE.0) {
            let cursor = {
                let mut input = self.input.borrow_mut();
                input.space_down = false;
                if input.refresh_hover() || input.state.is_color_picker_active() {
                    input.dirty = true;
                }
                self.current_cursor(&input)
            };
            self.apply_cursor(cursor);
        }
    }
}

impl WindowProcedure for AnnotateProcedure {
    fn message(
        &mut self,
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_MOUSEWHEEL => self.on_wheel(wparam, lparam),
            WM_LBUTTONDOWN => self.on_left_down(window, self.client_to_phys(lparam)),
            WM_MBUTTONDOWN => self.on_middle_down(window, self.client_to_phys(lparam)),
            WM_MOUSEMOVE => self.on_mouse_move(self.client_to_phys(lparam)),
            WM_LBUTTONUP => self.finish_drag(window, true),
            WM_MBUTTONUP => self.finish_drag(window, false),
            WM_RBUTTONDOWN => self.finish_drag(window, false),
            WM_RBUTTONUP => self.on_right_up(window, self.client_to_phys(lparam)),
            WM_KEYDOWN => self.on_key_down(window, wparam),
            WM_KEYUP => self.on_key_up(wparam),
            WM_SYSKEYDOWN | WM_SYSKEYUP
                if wparam.0 == usize::from(VK_MENU.0) || wparam.0 == usize::from(VK_SHIFT.0) =>
            {
                self.on_modifier_change();
            }
            WM_SETCURSOR => {
                let cursor = self.current_cursor(&self.input.borrow());
                self.apply_cursor(cursor);
                return Some(LRESULT(1));
            }
            WM_CAPTURECHANGED => {
                let mut input = self.input.borrow_mut();
                input.cancel_active_drag();
                input.drag = DragMode::None;
                if input.refresh_hover() {
                    input.dirty = true;
                }
            }
            WM_CLOSE | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_NCDESTROY => self.cancel(),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

fn key_down(vk: VIRTUAL_KEY) -> bool {
    // SAFETY: Reads the current UI message queue's virtual key state.
    unsafe { GetKeyState(i32::from(vk.0)) < 0 }
}
