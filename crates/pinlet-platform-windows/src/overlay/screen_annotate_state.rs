//! Shared UI-thread input state and system cursors for the screen annotate overlay.

use std::{sync::Arc, time::Instant};

use pinlet_core::{
    config::OcrHoldModifier,
    geometry::{MonitorId, PhysPoint, ScreenRect},
    image::CpuImage,
    ocr::{
        format_hex_color, hit_test_screen_annotate_ocr, sample_desktop_image_rgb,
        screen_annotate_ocr_active,
    },
    screen_annotate::{
        AnnotateColor, AnnotateCopyAction, AnnotationTool, CanvasPoint, CanvasRect,
        ScreenAnnotateState, Viewport,
    },
};
use pinlet_platform::OverlayError;
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::{
            CreateFontW, DeleteObject, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
            DEFAULT_PITCH, FF_SWISS, FW_NORMAL, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS,
        },
        UI::WindowsAndMessaging::{
            GetCursorPos, LoadCursorW, HCURSOR, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM,
            IDC_SIZEALL,
        },
    },
};

use crate::{clipboard::copy_text_to_clipboard, ocr_engine::OcrTask};

use super::{ocr_state::OcrOverlayState, screen_annotate_menu::AnnotateMenuAction};

/// Screen-pixel hit-test tolerance used by the Move tool for hovering and clicking items.
pub(super) const MOVE_HIT_TOLERANCE_PX: f32 = 8.0;
/// Border padding in physical pixels around the child `EDIT` control (~6px grab band around dashed edge).
pub(super) const POPUP_PAD: i32 = 9;
/// Outset in physical pixels from the text origin to the Direct2D dashed border.
pub(super) const BORDER_OUTSET_PX: f32 = 3.0;

#[derive(Copy, Clone)]
pub(super) struct AnnotateCursors {
    pub arrow: HCURSOR,
    pub crosshair: HCURSOR,
    pub hand: HCURSOR,
    pub ibeam: HCURSOR,
    pub sizeall: HCURSOR,
}

impl AnnotateCursors {
    pub(super) fn load() -> Result<Self, OverlayError> {
        // SAFETY: System-owned standard cursors with process-long lifetimes.
        let (arrow, crosshair, hand, ibeam, sizeall) = unsafe {
            (
                LoadCursorW(None, IDC_ARROW),
                LoadCursorW(None, IDC_CROSS),
                LoadCursorW(None, IDC_HAND),
                LoadCursorW(None, IDC_IBEAM),
                LoadCursorW(None, IDC_SIZEALL),
            )
        };
        let err = |e: windows::core::Error| OverlayError::Window(e.to_string());
        Ok(Self {
            arrow: arrow.map_err(err)?,
            crosshair: crosshair.map_err(err)?,
            hand: hand.map_err(err)?,
            ibeam: ibeam.map_err(err)?,
            sizeall: sizeall.map_err(err)?,
        })
    }
}

#[derive(Copy, Clone, Debug)]
pub(super) enum DragMode {
    None,
    Drawing,
    Moving,
    OcrSelect,
    Panning { last: CanvasPoint },
}

pub(super) enum AnnotateEnd {
    Copy { monitor: MonitorId },
    Save { monitor: MonitorId },
    Pin { monitor: MonitorId },
    ColorPicked { hex: String, rgb: [u8; 3] },
    Cancelled,
    Failed(String),
}

pub(super) struct PendingTextOpen {
    pub monitor_bounds: ScreenRect,
    pub owner: HWND,
    pub box_img: CanvasRect,
}

/// Live transparent text-editor snapshot rendered directly on the Direct2D overlay canvas.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct LiveTextEditorState {
    pub origin_img: CanvasPoint,
    pub box_width_img: f32,
    pub box_height_img: f32,
    pub color: AnnotateColor,
    pub font_size_img: f32,
    pub text: String,
    pub sel_start_utf16: u32,
    pub sel_end_utf16: u32,
    pub caret_visible: bool,
}

pub(super) struct AnnotateInputState {
    pub state: ScreenAnnotateState,
    pub drag: DragMode,
    pub space_down: bool,
    pub alt_down: bool,
    pub shift_down: bool,
    pub ocr_hold_modifier: OcrHoldModifier,
    pub ocr: OcrOverlayState,
    pub frozen_samples: Vec<(ScreenRect, Arc<CpuImage>)>,
    pub dirty: bool,
    pub shown: bool,
    pub hovered_item: Option<usize>,
    pub last_cursor_phys: Option<PhysPoint>,
    pub text_editor_active: bool,
    pub live_text_editor: Option<LiveTextEditorState>,
    pub pending_text_open: Option<PendingTextOpen>,
    pub pending_text_commit: bool,
    pub pending_text_cancel: bool,
    pub pending_menu: Option<(MonitorId, HWND, PhysPoint)>,
    pub end: Option<AnnotateEnd>,
}

impl AnnotateInputState {
    pub(super) fn new(
        desktop_bounds: ScreenRect,
        initial_cursor: Option<PhysPoint>,
        frozen_samples: Vec<(ScreenRect, Arc<CpuImage>)>,
        ocr_hold_modifier: OcrHoldModifier,
    ) -> Self {
        Self {
            state: ScreenAnnotateState::new(desktop_bounds),
            drag: DragMode::None,
            space_down: false,
            alt_down: false,
            shift_down: false,
            ocr_hold_modifier,
            ocr: OcrOverlayState::default(),
            frozen_samples,
            dirty: false,
            shown: false,
            hovered_item: None,
            last_cursor_phys: initial_cursor,
            text_editor_active: false,
            live_text_editor: None,
            pending_text_open: None,
            pending_text_commit: false,
            pending_text_cancel: false,
            pending_menu: None,
            end: None,
        }
    }

    /// Resolves the active Win32 cursor for the current tool, drag mode, and hold modifier state.
    pub(super) fn resolve_cursor(&self, cursors: AnnotateCursors) -> HCURSOR {
        if self.space_down || matches!(self.drag, DragMode::Panning { .. }) {
            cursors.hand
        } else if matches!(self.drag, DragMode::OcrSelect) {
            cursors.ibeam
        } else if matches!(self.drag, DragMode::Moving) {
            cursors.sizeall
        } else if self.ocr_active() && self.ocr.hovered_word {
            cursors.ibeam
        } else if self.state.is_color_picker_active() {
            cursors.crosshair
        } else if self.state.tool() == AnnotationTool::Move {
            if self.hovered_item.is_some() {
                cursors.sizeall
            } else {
                cursors.arrow
            }
        } else if self.state.tool() == AnnotationTool::Text {
            if self.hovered_item.is_some() {
                cursors.sizeall
            } else {
                cursors.crosshair
            }
        } else {
            cursors.crosshair
        }
    }

    /// Commits or cancels an in-progress drag when mouse capture is lost or interrupted.
    pub(super) fn cancel_active_drag(&mut self) {
        match self.drag {
            DragMode::Drawing => {
                self.state.finish_annotation();
                self.dirty = true;
            }
            DragMode::Moving => {
                self.state.finish_move();
                self.dirty = true;
            }
            DragMode::OcrSelect => {
                if self.ocr.cancel_drag() {
                    self.dirty = true;
                }
            }
            DragMode::Panning { .. } | DragMode::None => {}
        }
    }

    /// Returns `true` only when the configured OCR hold modifier is pressed and neither `Space`
    /// canvas panning nor live text-box editing is active.
    pub(super) fn ocr_active(&self) -> bool {
        screen_annotate_ocr_active(
            self.ocr_hold_modifier,
            self.alt_down,
            self.shift_down,
            self.space_down,
            self.text_editor_active,
        )
    }

    /// Recomputes `hovered_item` and OCR word hover from `last_cursor_phys`.
    /// Returns `true` if either hover target changed.
    pub(super) fn refresh_hover(&mut self) -> bool {
        let ocr_active = self.ocr_active();
        let idle =
            !self.space_down && !self.text_editor_active && matches!(self.drag, DragMode::None);
        let next = if idle && !ocr_active {
            match self.state.tool() {
                AnnotationTool::Move => self
                    .last_cursor_phys
                    .and_then(|pt| self.state.hit_test_movable_phys(pt, MOVE_HIT_TOLERANCE_PX)),
                AnnotationTool::Text => self.last_cursor_phys.and_then(|pt| {
                    self.state
                        .hit_test_text_note_phys(pt, MOVE_HIT_TOLERANCE_PX)
                }),
                _ => None,
            }
        } else {
            None
        };
        let item_changed = if next != self.hovered_item {
            self.hovered_item = next;
            true
        } else {
            false
        };
        let ocr_changed = if matches!(self.drag, DragMode::None) {
            if let Some(pt) = self.last_cursor_phys {
                let img = self.state.viewport().phys_to_image(pt);
                let hit = hit_test_screen_annotate_ocr(
                    &self.ocr.lines,
                    img.x,
                    img.y,
                    self.ocr_hold_modifier,
                    self.alt_down,
                    self.shift_down,
                    self.space_down,
                    self.text_editor_active,
                )
                .is_some();
                self.ocr.set_hovered(hit)
            } else {
                self.ocr.clear_hover()
            }
        } else {
            self.ocr.clear_hover()
        };
        item_changed || ocr_changed
    }

    /// Clears `hovered_item` and OCR hover, returning `true` if a highlight was previously active.
    pub(super) fn clear_hover(&mut self) -> bool {
        let had_item = self.hovered_item.take().is_some();
        let had_ocr = self.ocr.clear_hover();
        had_item || had_ocr
    }

    /// Polls background OCR completion and auto-dismiss timer for the in-overlay copy toast.
    pub(super) fn poll_ocr_and_toast(&mut self, ocr_task: &mut Option<OcrTask>) {
        if let Some(lines) = ocr_task.as_ref().and_then(OcrTask::try_take) {
            *ocr_task = None;
            self.ocr.set_lines(lines);
            if self.refresh_hover() {
                self.dirty = true;
            }
        }
        if self.ocr.tick_toast(Instant::now()) {
            self.dirty = true;
        }
    }

    /// Samples the frozen desktop RGB color at the current cursor (mapped through zoom & pan).
    pub(super) fn sample_cursor_rgb(&self) -> Option<(u8, u8, u8)> {
        let phys = self.last_cursor_phys?;
        let vp = self.state.viewport();
        let img = vp.phys_to_image(phys);
        let refs: Vec<(ScreenRect, &CpuImage)> = self
            .frozen_samples
            .iter()
            .map(|(b, img)| (*b, img.as_ref()))
            .collect();
        sample_desktop_image_rgb(vp.desktop_bounds(), &refs, img.x, img.y)
    }

    /// Samples the pixel at `last_cursor_phys`, copies `#RRGGBB` to clipboard, and exits.
    pub(super) fn pick_color_and_exit(&mut self, window: HWND) -> bool {
        let Some((r, g, b)) = self.sample_cursor_rgb() else {
            return false;
        };
        let hex = format_hex_color(r, g, b);
        let _ = copy_text_to_clipboard(window, &hex);
        self.end.get_or_insert(AnnotateEnd::ColorPicked {
            hex,
            rgb: [r, g, b],
        });
        true
    }

    /// Handles `Ctrl+C`: copies hovered pixel `#RRGGBB` only when `ColorPicker` is active;
    /// in every other tool copies active OCR selection or the magnified & annotated image view.
    pub(super) fn handle_ctrl_c(&mut self, window: HWND, monitor: MonitorId) {
        match self.state.ctrl_c_action() {
            AnnotateCopyAction::CopyColor => {
                self.pick_color_and_exit(window);
            }
            AnnotateCopyAction::CopyImage => {
                if self.ocr.copy_selection(window) {
                    self.dirty = true;
                    return;
                }
                if self.text_editor_active {
                    self.pending_text_commit = true;
                }
                self.state.finish_move();
                self.state.finish_annotation();
                self.end.get_or_insert(AnnotateEnd::Copy { monitor });
            }
        }
    }

    pub(super) fn apply_menu_action(
        &mut self,
        monitor: MonitorId,
        action: AnnotateMenuAction,
    ) -> Option<AnnotateEnd> {
        let mut cursor_pt = POINT::default();
        // SAFETY: Output POINT is writable on this Per-Monitor V2 UI thread.
        if unsafe { GetCursorPos(&mut cursor_pt) }.is_ok() {
            self.last_cursor_phys = Some(PhysPoint {
                x: cursor_pt.x,
                y: cursor_pt.y,
            });
        }
        match action {
            AnnotateMenuAction::Tool(tool) => {
                self.state.set_tool(tool);
                self.ocr.clear_selection();
                self.refresh_hover();
                self.dirty = true;
                None
            }
            AnnotateMenuAction::Color(color) => {
                self.state.set_color(color);
                self.dirty = true;
                None
            }
            AnnotateMenuAction::Width(width) => {
                self.state.set_width(width);
                self.dirty = true;
                None
            }
            AnnotateMenuAction::Undo => {
                if self.state.undo() {
                    self.refresh_hover();
                    self.dirty = true;
                }
                None
            }
            AnnotateMenuAction::Clear => {
                if self.state.clear() || self.ocr.clear_selection() {
                    self.clear_hover();
                    self.dirty = true;
                }
                None
            }
            AnnotateMenuAction::Copy => Some(AnnotateEnd::Copy { monitor }),
            AnnotateMenuAction::Save => Some(AnnotateEnd::Save { monitor }),
            AnnotateMenuAction::Pin => Some(AnnotateEnd::Pin { monitor }),
            AnnotateMenuAction::Exit => Some(AnnotateEnd::Cancelled),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct PopupLayout {
    pub popup_frame: ScreenRect,
    pub edit_width: i32,
    pub edit_height: i32,
    pub font_height_px: i32,
    pub line_height_px: i32,
    pub origin_img: CanvasPoint,
    pub box_width_img: f32,
}

pub(super) fn compute_popup_layout(
    monitor_bounds: ScreenRect,
    vp: &Viewport,
    box_img: CanvasRect,
    font_size_img: f32,
) -> PopupLayout {
    let zoom = vp.zoom().max(1.0);
    let font_px = (font_size_img * zoom).round().max(12.0) as i32;
    let line_height_px = ((font_px as f32) * 1.32).ceil().max(font_px as f32 + 4.0) as i32;
    let tl_phys = vp.image_to_phys(CanvasPoint::new(box_img.x, box_img.y));
    let br_phys = vp.image_to_phys(CanvasPoint::new(box_img.right(), box_img.bottom()));

    let max_edit_w = (monitor_bounds.w as i32 - POPUP_PAD * 2).max(40);
    let max_edit_h = (monitor_bounds.h as i32 - POPUP_PAD * 2).max(line_height_px);
    let min_edit_w = (font_px * 3).max(80).min(max_edit_w);
    let min_edit_h = (line_height_px + 6).min(max_edit_h);

    let edit_w = (br_phys.x - tl_phys.x).clamp(min_edit_w, max_edit_w);
    let edit_h = (br_phys.y - tl_phys.y).clamp(min_edit_h, max_edit_h);
    let popup_w = (edit_w + POPUP_PAD * 2) as u32;
    let popup_h = (edit_h + POPUP_PAD * 2) as u32;
    let (popup_x, popup_y) = clamp_dragged_popup_origin(
        monitor_bounds,
        tl_phys.x - POPUP_PAD,
        tl_phys.y - POPUP_PAD,
        popup_w as i32,
        popup_h as i32,
    );
    let origin_img = vp.clamp_image_point(vp.phys_to_image(PhysPoint {
        x: popup_x + POPUP_PAD,
        y: popup_y + POPUP_PAD,
    }));
    PopupLayout {
        popup_frame: ScreenRect::new(popup_x, popup_y, popup_w, popup_h),
        edit_width: edit_w,
        edit_height: edit_h,
        font_height_px: font_px,
        line_height_px,
        origin_img,
        box_width_img: (edit_w as f32 / zoom).max(1.0),
    }
}

/// Clamps a dragged text-editor popup's top-left physical coordinates inside `bounds`.
pub(super) fn clamp_dragged_popup_origin(
    bounds: ScreenRect,
    x: i32,
    y: i32,
    popup_w: i32,
    popup_h: i32,
) -> (i32, i32) {
    let max_x = (bounds.right() - i64::from(popup_w.max(0)))
        .clamp(i64::from(bounds.x), i64::from(i32::MAX)) as i32;
    let max_y = (bounds.bottom() - i64::from(popup_h.max(0)))
        .clamp(i64::from(bounds.y), i64::from(i32::MAX)) as i32;
    (x.clamp(bounds.x, max_x), y.clamp(bounds.y, max_y))
}

/// Normalizes `\r\n` / `\r` line endings in UTF-16 while remapping `EM_GETSEL` UTF-16 offsets
/// so DirectWrite caret & selection indices remain exact across multiline edits.
pub(super) fn normalize_utf16_and_selection(
    raw: &[u16],
    sel_start: u32,
    sel_end: u32,
) -> (String, u32, u32) {
    let mut normalized = Vec::with_capacity(raw.len());
    let mut map = Vec::with_capacity(raw.len() + 1);
    let mut i = 0;
    while i < raw.len() {
        map.push(normalized.len() as u32);
        if raw[i] == b'\r' as u16 {
            normalized.push(b'\n' as u16);
            if raw.get(i + 1) == Some(&(b'\n' as u16)) {
                i += 1;
                map.push(normalized.len() as u32);
            }
        } else {
            normalized.push(raw[i]);
        }
        i += 1;
    }
    map.push(normalized.len() as u32);
    let remap = |idx: u32| {
        map.get(idx as usize)
            .copied()
            .unwrap_or(normalized.len() as u32)
    };
    (
        String::from_utf16_lossy(&normalized),
        remap(sel_start),
        remap(sel_end),
    )
}

pub(super) struct OwnedFont(pub HFONT);

impl OwnedFont {
    pub(super) fn segoe_ui_px(pixel_height: i32) -> Self {
        let h = -(pixel_height.max(12));
        // SAFETY: CreateFontW reads only the static wide literal and returns an owned GDI font.
        Self(unsafe {
            CreateFontW(
                h,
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
        })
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
