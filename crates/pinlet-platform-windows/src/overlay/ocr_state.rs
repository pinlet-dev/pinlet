//! Shared UI-thread OCR hover, drag selection, clipboard copy, and lightweight toast state
//! used by both `Ctrl+Alt+P` (Selection) and `Ctrl+Alt+Z` (Screen Annotate) overlays.

use std::time::{Duration, Instant};

use pinlet_core::ocr::{
    hit_test_ocr_word, select_ocr_words_in_drag, OcrLineBox, RectF as OcrRectF,
};
use windows::Win32::Foundation::HWND;

use crate::{clipboard::copy_text_to_clipboard, system::locale};

const OCR_DRAG_THRESHOLD_PX: f32 = 2.5;
const OVERLAY_TOAST_DURATION: Duration = Duration::from_millis(1800);

#[derive(Default)]
pub(super) struct OcrOverlayState {
    pub lines: Vec<OcrLineBox>,
    pub hovered_word: bool,
    drag_anchor_img: Option<(f32, f32)>,
    drag_start_screen: Option<(f32, f32)>,
    pub drag_active: bool,
    pub highlight_rects: Vec<OcrRectF>,
    pub selected_text: String,
    toast: Option<(String, Instant)>,
}

impl OcrOverlayState {
    pub(super) fn is_dragging(&self) -> bool {
        self.drag_anchor_img.is_some()
    }

    pub(super) fn set_lines(&mut self, lines: Vec<OcrLineBox>) {
        self.lines = lines;
    }

    pub(super) fn set_hovered(&mut self, next: bool) -> bool {
        if next != self.hovered_word {
            self.hovered_word = next;
            true
        } else {
            false
        }
    }

    pub(super) fn update_hover(&mut self, img_x: f32, img_y: f32) -> bool {
        let next = !self.lines.is_empty() && hit_test_ocr_word(&self.lines, img_x, img_y).is_some();
        self.set_hovered(next)
    }

    pub(super) fn clear_hover(&mut self) -> bool {
        if self.hovered_word {
            self.hovered_word = false;
            true
        } else {
            false
        }
    }

    pub(super) fn begin_drag(&mut self, img_x: f32, img_y: f32, screen_x: f32, screen_y: f32) {
        self.drag_anchor_img = Some((img_x, img_y));
        self.drag_start_screen = Some((screen_x, screen_y));
        self.drag_active = false;
    }

    pub(super) fn update_drag(
        &mut self,
        img_x: f32,
        img_y: f32,
        screen_x: f32,
        screen_y: f32,
    ) -> bool {
        let Some((ax, ay)) = self.drag_anchor_img else {
            return false;
        };
        if !self.drag_active {
            if let Some((sx, sy)) = self.drag_start_screen {
                if (screen_x - sx).hypot(screen_y - sy) < OCR_DRAG_THRESHOLD_PX {
                    return false;
                }
            }
            self.drag_active = true;
        }
        let (rects, text) = select_ocr_words_in_drag(&self.lines, ax, ay, img_x, img_y);
        if rects != self.highlight_rects || text != self.selected_text {
            self.highlight_rects = rects;
            self.selected_text = text;
            true
        } else {
            false
        }
    }

    /// Completes an OCR drag. If dragged over non-empty text, writes it to the clipboard and shows
    /// an in-overlay toast while keeping the highlight. A plain click clears any prior highlight.
    pub(super) fn finish_drag(&mut self, owner: HWND) -> bool {
        let was_pending = self.drag_anchor_img.take().is_some();
        self.drag_start_screen = None;
        let was_active = std::mem::take(&mut self.drag_active);
        if !was_pending {
            return false;
        }
        if was_active {
            if !self.selected_text.is_empty() {
                if copy_text_to_clipboard(owner, &self.selected_text).is_ok() {
                    self.show_copied_toast();
                }
            } else {
                self.highlight_rects.clear();
            }
            true
        } else {
            self.clear_selection()
        }
    }

    /// Cancels an in-progress drag gesture without discarding an already-committed highlight.
    pub(super) fn cancel_drag(&mut self) -> bool {
        let had = self.drag_anchor_img.take().is_some();
        self.drag_start_screen = None;
        self.drag_active = false;
        had
    }

    /// Copies the currently highlighted OCR text (`Ctrl+C`) and shows the lightweight toast.
    pub(super) fn copy_selection(&mut self, owner: HWND) -> bool {
        if self.selected_text.is_empty() {
            return false;
        }
        if copy_text_to_clipboard(owner, &self.selected_text).is_ok() {
            self.show_copied_toast();
        }
        true
    }

    pub(super) fn clear_selection(&mut self) -> bool {
        let had = !self.highlight_rects.is_empty() || !self.selected_text.is_empty();
        self.highlight_rects.clear();
        self.selected_text.clear();
        had
    }

    pub(super) fn show_copied_toast(&mut self) {
        self.toast = Some((
            locale::strings().ocr_copied_toast.to_owned(),
            Instant::now() + OVERLAY_TOAST_DURATION,
        ));
    }

    pub(super) fn tick_toast(&mut self, now: Instant) -> bool {
        if self
            .toast
            .as_ref()
            .is_some_and(|(_, expiry)| now >= *expiry)
        {
            self.toast = None;
            true
        } else {
            false
        }
    }

    pub(super) fn toast_deadline(&self) -> Option<Instant> {
        self.toast.as_ref().map(|(_, expiry)| *expiry)
    }

    pub(super) fn toast_text(&self) -> Option<&str> {
        self.toast.as_ref().map(|(text, _)| text.as_str())
    }
}

#[cfg(test)]
mod tests {
    use pinlet_core::{
        config::OcrHoldModifier,
        geometry::{PhysPoint, ScreenRect},
        ocr::{OcrLineBox, OcrWordBox},
        screen_annotate::AnnotationTool,
    };
    use windows::Win32::UI::WindowsAndMessaging::HCURSOR;

    use crate::overlay::screen_annotate_state::{AnnotateCursors, AnnotateInputState};

    #[test]
    fn unmodified_screen_annotate_never_returns_ibeam_or_ocr_hover_across_all_tools() {
        let mut tags = [0u8; 5];
        let base = tags.as_mut_ptr();
        let cursors = AnnotateCursors {
            arrow: HCURSOR(base.cast()),
            crosshair: HCURSOR(base.wrapping_add(1).cast()),
            hand: HCURSOR(base.wrapping_add(2).cast()),
            ibeam: HCURSOR(base.wrapping_add(3).cast()),
            sizeall: HCURSOR(base.wrapping_add(4).cast()),
        };
        let mut input = AnnotateInputState::new(
            ScreenRect::new(0, 0, 1920, 1080),
            Some(PhysPoint { x: 40, y: 40 }),
            Vec::new(),
            OcrHoldModifier::Alt,
        );
        input
            .ocr
            .set_lines(vec![OcrLineBox::from_words(vec![OcrWordBox::new(
                "Hello", 20.0, 20.0, 80.0, 30.0,
            )])]);

        for tool in [
            AnnotationTool::Move,
            AnnotationTool::Brush,
            AnnotationTool::Arrow,
            AnnotationTool::Rect,
            AnnotationTool::Mosaic,
            AnnotationTool::Text,
            AnnotationTool::Eraser,
            AnnotationTool::ColorPicker,
        ] {
            input.state.set_tool(tool);
            input.refresh_hover();
            assert!(!input.ocr.hovered_word, "OCR hover leaked in {tool:?}");
            assert_ne!(
                input.resolve_cursor(cursors),
                cursors.ibeam,
                "IDC_IBEAM leaked without modifier in {tool:?}"
            );
        }

        // Holding the configured Alt modifier enables OCR hover & I-beam; Space pan overrides it.
        input.alt_down = true;
        input.refresh_hover();
        assert!(input.ocr.hovered_word);
        assert_eq!(input.resolve_cursor(cursors), cursors.ibeam);

        input.space_down = true;
        input.refresh_hover();
        assert!(!input.ocr.hovered_word);
        assert_eq!(input.resolve_cursor(cursors), cursors.hand);

        // Releasing both immediately restores the active tool cursor.
        input.space_down = false;
        input.alt_down = false;
        input.refresh_hover();
        assert!(!input.ocr.hovered_word);
        assert_ne!(input.resolve_cursor(cursors), cursors.ibeam);
    }
}
