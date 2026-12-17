use std::{cell::RefCell, rc::Rc};

use pinlet_core::{
    geometry::{MonitorInfo, PhysPoint, ScreenRect},
    hotkey::Modifiers,
    selection::DragTracker,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{
            GetCapture, GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_ESCAPE, VK_MENU,
            VK_RETURN, VK_SHIFT,
        },
        WindowsAndMessaging::{
            SetCursor, HCURSOR, WM_CAPTURECHANGED, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED,
            WM_ERASEBKGND, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
            WM_NCDESTROY, WM_RBUTTONDOWN, WM_SETCURSOR, WM_SYSKEYDOWN, WM_SYSKEYUP,
        },
    },
};

use crate::{
    overlay::selection_toolbar::{
        hit_test_locked_toolbar, hit_test_toolbar, point_in_locked_toolbar, LockedAction,
        OverlayMode, ToolbarAction,
    },
    win_util::{
        lparam::{get_x_lparam, get_y_lparam},
        wndclass::WindowProcedure,
    },
};

use super::{InputState, SelectionEnd, FOCUS_GRACE};

const VK_C: usize = 0x43;

pub(super) struct SelectionProcedure {
    pub monitor: MonitorInfo,
    pub input: Rc<RefCell<InputState>>,
    pub min_selection_px: u32,
    pub crosshair: HCURSOR,
}

impl SelectionProcedure {
    fn point(&self, lparam: LPARAM) -> PhysPoint {
        PhysPoint {
            x: self.monitor.bounds.x.saturating_add(get_x_lparam(lparam)),
            y: self.monitor.bounds.y.saturating_add(get_y_lparam(lparam)),
        }
    }

    fn cancel(&self) {
        let mut input = self.input.borrow_mut();
        if input.shown_at.is_some() {
            input.end.get_or_insert(SelectionEnd::Cancelled);
        }
    }

    fn ocr_mode_active(&self, input: &InputState, point: PhysPoint) -> bool {
        input.view.mode == OverlayMode::Capture
            && input.view.drag.is_none()
            && (input.alt_down
                || input.view.locked.is_some_and(|(mon, rect)| {
                    mon == self.monitor.id && rect.contains_point(point)
                }))
    }

    fn current_cursor(&self, input: &InputState) -> HCURSOR {
        let on_toolbar = input.view.pointer.is_some_and(|(mon, pt)| {
            if mon != self.monitor.id {
                return false;
            }
            let top_hit = !input.view.has_started_drag
                && hit_test_toolbar(&self.monitor, pt, input.view.mode).is_some();
            let locked_hit = input.view.mode == OverlayMode::Capture
                && input.view.drag.is_none()
                && input.view.locked.is_some_and(|(m, rect)| {
                    m == mon && point_in_locked_toolbar(&self.monitor, rect, pt)
                });
            top_hit || locked_hit
        });
        if on_toolbar && !input.arrow.is_invalid() {
            input.arrow
        } else if (input.ocr.drag_active || input.ocr.hovered_word) && !input.ibeam.is_invalid() {
            input.ibeam
        } else {
            self.crosshair
        }
    }

    fn apply_cursor(&self, cursor: HCURSOR) {
        // SAFETY: All cursors are shared system-owned handles loaded before window creation.
        unsafe { SetCursor(Some(cursor)) };
    }

    fn refresh_ocr_hover(&self, input: &mut InputState, point: PhysPoint) {
        if self.ocr_mode_active(input, point) {
            let (ix, iy) = to_image_xy(point, input.desktop_bounds);
            input.ocr.update_hover(ix, iy);
        } else {
            input.ocr.clear_hover();
        }
    }

    fn mouse_move(&self, point: PhysPoint) {
        let cursor = {
            let mut input = self.input.borrow_mut();
            input.alt_down = alt_down();
            input.view.pointer = Some((self.monitor.id, point));
            if input.ocr.is_dragging() {
                let (ix, iy) = to_image_xy(point, input.desktop_bounds);
                let sx = (point.x - self.monitor.bounds.x) as f32;
                let sy = (point.y - self.monitor.bounds.y) as f32;
                input.ocr.update_drag(ix, iy, sx, sy);
            } else if let Some(drag) = &mut input.view.drag {
                drag.update(point);
            } else {
                self.refresh_ocr_hover(&mut input, point);
            }
            input.dirty = true;
            self.current_cursor(&input)
        };
        self.apply_cursor(cursor);
    }

    fn mouse_down(&self, window: HWND, point: PhysPoint) {
        let cursor = {
            let mut input = self.input.borrow_mut();
            if input.end.is_some() || input.view.drag.is_some() || input.ocr.is_dragging() {
                return;
            }
            input.alt_down = alt_down();
            if !input.view.has_started_drag {
                if let Some(action) = hit_test_toolbar(&self.monitor, point, input.view.mode) {
                    match action {
                        ToolbarAction::Capture => {
                            input.view.mode = OverlayMode::Capture;
                            input.dirty = true;
                        }
                        ToolbarAction::OcrRegion => {
                            input.view.mode = OverlayMode::OcrRegion;
                            input.view.locked = None;
                            input.ocr.clear_selection();
                            input.ocr.clear_hover();
                            input.dirty = true;
                        }
                        ToolbarAction::RecordRegion => {
                            input.view.mode = OverlayMode::RecordRegion;
                            input.view.locked = None;
                            input.ocr.clear_selection();
                            input.ocr.clear_hover();
                            input.dirty = true;
                        }
                        ToolbarAction::RecordFullScreen => {
                            input.end = Some(SelectionEnd::RecordFullScreen {
                                monitor: self.monitor.id,
                            });
                        }
                    }
                    return;
                }
            }
            if input.view.mode == OverlayMode::Capture {
                if let Some((mon, rect)) = input.view.locked {
                    if mon == self.monitor.id {
                        if let Some(action) = hit_test_locked_toolbar(&self.monitor, rect, point) {
                            match action {
                                LockedAction::ScrollCapture => {
                                    input.end =
                                        Some(SelectionEnd::ScrollCapture { monitor: mon, rect });
                                }
                                LockedAction::Confirm => {
                                    input.end = Some(SelectionEnd::Completed {
                                        monitor: mon,
                                        rect,
                                        modifiers: Modifiers::empty(),
                                        mode: OverlayMode::Capture,
                                    });
                                }
                                LockedAction::Cancel => {
                                    input.end = Some(SelectionEnd::Cancelled);
                                }
                            }
                            return;
                        }
                        if point_in_locked_toolbar(&self.monitor, rect, point) {
                            return;
                        }
                    }
                }
            }
            if self.ocr_mode_active(&input, point) {
                let (ix, iy) = to_image_xy(point, input.desktop_bounds);
                let sx = (point.x - self.monitor.bounds.x) as f32;
                let sy = (point.y - self.monitor.bounds.y) as f32;
                input.ocr.begin_drag(ix, iy, sx, sy);
                input.view.pointer = Some((self.monitor.id, point));
                input.dirty = true;
                self.current_cursor(&input)
            } else {
                input.view.locked = None;
                input.ocr.clear_selection();
                input.ocr.clear_hover();
                input.view.drag = Some(DragTracker::begin(point, &self.monitor));
                input.view.has_started_drag = true;
                input.view.pointer = Some((self.monitor.id, point));
                input.dirty = true;
                self.crosshair
            }
        };
        self.apply_cursor(cursor);
        // SAFETY: This is the live popup receiving the button press on its owner thread.
        let captured = unsafe {
            SetCapture(window);
            GetCapture()
        };
        if captured != window {
            self.input.borrow_mut().end = Some(SelectionEnd::Failed(
                "Could not capture the selection pointer".into(),
            ));
        }
    }

    fn mouse_up(&self, window: HWND, point: PhysPoint) {
        let cursor = {
            let mut input = self.input.borrow_mut();
            if input.ocr.is_dragging() {
                input.view.pointer = Some((self.monitor.id, point));
                input.ocr.finish_drag(window);
                self.refresh_ocr_hover(&mut input, point);
                input.dirty = true;
                Some(self.current_cursor(&input))
            } else {
                let Some(drag) = input.view.drag.take() else {
                    return;
                };
                input.view.pointer = Some((self.monitor.id, point));
                input.dirty = true;
                if input.end.is_none() {
                    if let Some(rect) = drag.finish(point, self.min_selection_px) {
                        let mode = input.view.mode;
                        let modifiers = release_modifiers();
                        if mode == OverlayMode::OcrRegion {
                            input.end = Some(SelectionEnd::OcrRegion {
                                monitor: drag.monitor_id(),
                                rect,
                            });
                        } else if mode == OverlayMode::Capture && modifiers.is_empty() {
                            input.view.locked = Some((drag.monitor_id(), rect));
                            self.refresh_ocr_hover(&mut input, point);
                        } else {
                            input.end = Some(SelectionEnd::Completed {
                                monitor: drag.monitor_id(),
                                rect,
                                modifiers,
                                mode,
                            });
                        }
                    }
                }
                Some(self.current_cursor(&input))
            }
        };
        // SAFETY: The current UI thread set the capture for the drag just removed.
        let _ = unsafe { ReleaseCapture() };
        if let Some(cursor) = cursor {
            self.apply_cursor(cursor);
        }
    }

    fn on_key_down(&self, window: HWND, wparam: WPARAM) {
        let vk = wparam.0;
        if vk == usize::from(VK_ESCAPE.0) {
            self.cancel();
            return;
        }
        if vk == usize::from(VK_RETURN.0) {
            let mut input = self.input.borrow_mut();
            if input.end.is_none() {
                if let Some((monitor, rect)) = input.view.locked {
                    input.end = Some(SelectionEnd::Completed {
                        monitor,
                        rect,
                        modifiers: release_modifiers(),
                        mode: input.view.mode,
                    });
                }
            }
            return;
        }
        if vk == VK_C && ctrl_down() {
            let mut input = self.input.borrow_mut();
            if input.end.is_some() {
                return;
            }
            if input.ocr.copy_selection(window) {
                input.dirty = true;
                return;
            }
            if let Some((monitor, rect)) = input.view.locked {
                input.end = Some(SelectionEnd::Completed {
                    monitor,
                    rect,
                    modifiers: Modifiers::CTRL,
                    mode: input.view.mode,
                });
            }
        }
    }

    fn on_alt_change(&self, down: bool) {
        let cursor = {
            let mut input = self.input.borrow_mut();
            input.alt_down = down;
            if let Some((mon_id, pt)) = input.view.pointer {
                if mon_id == self.monitor.id {
                    self.refresh_ocr_hover(&mut input, pt);
                }
            }
            self.current_cursor(&input)
        };
        self.apply_cursor(cursor);
    }
}

impl WindowProcedure for SelectionProcedure {
    fn message(
        &mut self,
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_MOUSEMOVE => self.mouse_move(self.point(lparam)),
            WM_LBUTTONDOWN => self.mouse_down(window, self.point(lparam)),
            WM_LBUTTONUP => self.mouse_up(window, self.point(lparam)),
            WM_SETCURSOR => {
                let cursor = self.current_cursor(&self.input.borrow());
                self.apply_cursor(cursor);
                return Some(LRESULT(1));
            }
            WM_RBUTTONDOWN | WM_CLOSE | WM_DPICHANGED | WM_DISPLAYCHANGE | WM_NCDESTROY => {
                self.cancel()
            }
            WM_KEYDOWN => self.on_key_down(window, wparam),
            WM_SYSKEYDOWN if wparam.0 == usize::from(VK_MENU.0) => self.on_alt_change(true),
            WM_SYSKEYUP if wparam.0 == usize::from(VK_MENU.0) => self.on_alt_change(false),
            WM_KILLFOCUS => {
                let input = self.input.borrow();
                let focus = HWND(wparam.0 as *mut _);
                let cancel = input
                    .shown_at
                    .is_some_and(|shown| shown.elapsed() >= FOCUS_GRACE)
                    && !input.windows.contains(&focus);
                drop(input);
                if cancel {
                    self.cancel();
                }
            }
            WM_CAPTURECHANGED => {
                let mut input = self.input.borrow_mut();
                if input.ocr.cancel_drag() {
                    input.dirty = true;
                } else if input.view.drag.is_some() {
                    drop(input);
                    self.cancel();
                }
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

fn to_image_xy(point: PhysPoint, desktop: ScreenRect) -> (f32, f32) {
    ((point.x - desktop.x) as f32, (point.y - desktop.y) as f32)
}

fn ctrl_down() -> bool {
    // SAFETY: Reads the current UI message queue's Ctrl key state.
    unsafe { GetKeyState(i32::from(VK_CONTROL.0)) < 0 }
}

fn alt_down() -> bool {
    // SAFETY: Reads the current UI message queue's Alt key state.
    unsafe { GetKeyState(i32::from(VK_MENU.0)) < 0 }
}

fn release_modifiers() -> Modifiers {
    // SAFETY: These queries read the current UI message queue's key state.
    let (ctrl, shift) = unsafe {
        (
            GetKeyState(i32::from(VK_CONTROL.0)),
            GetKeyState(i32::from(VK_SHIFT.0)),
        )
    };
    Modifiers::from_bits_truncate(
        if ctrl < 0 { Modifiers::CTRL.bits() } else { 0 }
            | if shift < 0 {
                Modifiers::SHIFT.bits()
            } else {
                0
            },
    )
}
