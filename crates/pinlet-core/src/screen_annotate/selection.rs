//! Selection, hit-testing, move-drag, and undoable text-box deletion for `ScreenAnnotateState`.

use crate::geometry::PhysPoint;

use super::{
    hit_test_movable_item, hit_test_text_note, is_movable_item, translate_item, ActiveMove,
    AnnotationItem, CanvasPoint, HistoryAction, ScreenAnnotateState,
};

impl ScreenAnnotateState {
    /// Returns the index of the currently selected committed annotation, if any.
    pub const fn selected_item_index(&self) -> Option<usize> {
        self.selected_item_index
    }

    /// Returns the selected item index when it points to a committed `TextNote`.
    pub fn selected_text_note_index(&self) -> Option<usize> {
        self.selected_item_index
            .filter(|&idx| matches!(self.items.get(idx), Some(AnnotationItem::TextNote(_))))
    }

    /// Sets `selected_item_index` to a valid item index (or `None`), returning `true` if changed.
    pub fn select_item(&mut self, index: Option<usize>) -> bool {
        let next = index.filter(|&idx| idx < self.items.len());
        if self.selected_item_index == next {
            return false;
        }
        self.selected_item_index = next;
        true
    }

    /// Clears `selected_item_index`, returning `true` if an item was previously selected.
    pub fn clear_selection(&mut self) -> bool {
        self.selected_item_index.take().is_some()
    }

    /// Removes the currently selected `TextNote` from `items` and records
    /// `HistoryAction::DeleteItem` on the undo stack so `Ctrl+Z` restores it in place.
    ///
    /// Returns `false` if nothing is selected or the selected item is not a `TextNote`.
    pub fn delete_selected_text_box(&mut self) -> bool {
        let Some(index) = self.selected_item_index else {
            return false;
        };
        if !matches!(self.items.get(index), Some(AnnotationItem::TextNote(_))) {
            return false;
        }
        self.cancel_move();
        self.finish_annotation();
        if !matches!(self.items.get(index), Some(AnnotationItem::TextNote(_))) {
            self.selected_item_index = None;
            return false;
        }
        let item = self.items.remove(index);
        self.history.push(HistoryAction::DeleteItem { index, item });
        self.selected_item_index = None;
        true
    }

    /// Hit-tests committed movable annotations at a canvas-screen coordinate, converting
    /// `tolerance_screen` (in screen pixels) into original image space using the current zoom.
    pub fn hit_test_movable_screen(
        &self,
        screen_point: CanvasPoint,
        tolerance_screen: f32,
    ) -> Option<usize> {
        let img = self.viewport.screen_to_image(screen_point);
        let tol_img = tolerance_screen.max(0.0) / self.viewport.zoom();
        hit_test_movable_item(&self.items, img.x, img.y, tol_img)
    }

    /// Hit-tests committed movable annotations at a virtual-desktop physical coordinate.
    pub fn hit_test_movable_phys(
        &self,
        phys_point: PhysPoint,
        tolerance_screen: f32,
    ) -> Option<usize> {
        let screen = self.viewport.phys_to_screen(phys_point);
        self.hit_test_movable_screen(screen, tolerance_screen)
    }

    pub fn hit_test_text_note_screen(
        &self,
        screen_point: CanvasPoint,
        tol_px: f32,
    ) -> Option<usize> {
        let img = self.viewport.screen_to_image(screen_point);
        hit_test_text_note(
            &self.items,
            img.x,
            img.y,
            tol_px.max(0.0) / self.viewport.zoom(),
        )
    }

    pub fn hit_test_text_note_phys(&self, phys_point: PhysPoint, tol_px: f32) -> Option<usize> {
        self.hit_test_text_note_screen(self.viewport.phys_to_screen(phys_point), tol_px)
    }

    /// Begins selecting/dragging the top-most movable annotation under `screen_point`, returning
    /// its index. Clears `selected_item_index` when clicking blank canvas space.
    pub fn begin_move_screen(&mut self, screen_point: CanvasPoint, tol_px: f32) -> Option<usize> {
        self.finish_move();
        self.finish_annotation();
        let Some(index) = self.hit_test_movable_screen(screen_point, tol_px) else {
            self.selected_item_index = None;
            return None;
        };
        self.start_active_move(index, screen_point)
    }

    /// Begins selecting/dragging the top-most movable annotation under a physical desktop coordinate.
    pub fn begin_move_phys(&mut self, phys_point: PhysPoint, tol_px: f32) -> Option<usize> {
        self.begin_move_screen(self.viewport.phys_to_screen(phys_point), tol_px)
    }

    /// Begins selecting/dragging the top-most committed `TextNote` under `screen_point`, returning
    /// its index. Clears `selected_item_index` when clicking blank canvas space.
    pub fn begin_move_text_note_screen(
        &mut self,
        screen_point: CanvasPoint,
        tol_px: f32,
    ) -> Option<usize> {
        self.finish_move();
        self.finish_annotation();
        let Some(index) = self.hit_test_text_note_screen(screen_point, tol_px) else {
            self.selected_item_index = None;
            return None;
        };
        self.start_active_move(index, screen_point)
    }

    /// Begins selecting/dragging the top-most committed `TextNote` under a physical desktop coordinate.
    pub fn begin_move_text_note_phys(
        &mut self,
        phys_point: PhysPoint,
        tol_px: f32,
    ) -> Option<usize> {
        self.begin_move_text_note_screen(self.viewport.phys_to_screen(phys_point), tol_px)
    }

    fn start_active_move(&mut self, index: usize, screen_point: CanvasPoint) -> Option<usize> {
        let anchor = self.viewport.screen_to_image(screen_point);
        self.selected_item_index = Some(index);
        self.active_move = Some(ActiveMove {
            index,
            anchor,
            current_dx: 0.0,
            current_dy: 0.0,
        });
        Some(index)
    }

    /// Updates the live image-space offset of an active move drag.
    pub fn update_move_screen(&mut self, screen_point: CanvasPoint) -> bool {
        let img = self.viewport.screen_to_image(screen_point);
        if !img.x.is_finite() || !img.y.is_finite() {
            return false;
        }
        let Some(mv) = &mut self.active_move else {
            return false;
        };
        let next_dx = img.x - mv.anchor.x;
        let next_dy = img.y - mv.anchor.y;
        if (next_dx - mv.current_dx).abs() < 1e-4 && (next_dy - mv.current_dy).abs() < 1e-4 {
            return false;
        }
        mv.current_dx = next_dx;
        mv.current_dy = next_dy;
        true
    }

    /// Updates the live offset of an active move drag from a physical desktop coordinate.
    pub fn update_move_phys(&mut self, phys_point: PhysPoint) -> bool {
        let screen = self.viewport.phys_to_screen(phys_point);
        self.update_move_screen(screen)
    }

    /// Finalizes an active move drag, translating the target item and recording a
    /// `HistoryAction::MoveItem` entry when the displacement is non-zero.
    ///
    /// Keeps `selected_item_index` pointing at the clicked/moved item.
    pub fn finish_move(&mut self) -> bool {
        let Some(mv) = self.active_move.take() else {
            return false;
        };
        if mv.current_dx.hypot(mv.current_dy) < 1e-3 {
            return false;
        }
        self.commit_move(mv.index, mv.current_dx, mv.current_dy)
    }

    /// Cancels an active move drag without modifying `items` or pushing a history entry.
    pub fn cancel_move(&mut self) -> bool {
        self.active_move.take().is_some()
    }

    /// Translates `items[index]` by `(dx, dy)` and records `HistoryAction::MoveItem` on the undo
    /// stack. Returns `false` for invalid indices, non-movable items, or zero/non-finite deltas.
    pub fn commit_move(&mut self, index: usize, dx: f32, dy: f32) -> bool {
        if !dx.is_finite() || !dy.is_finite() || dx.hypot(dy) < 1e-6 {
            return false;
        }
        let Some(item) = self.items.get_mut(index) else {
            return false;
        };
        if !is_movable_item(item) {
            return false;
        }
        translate_item(item, dx, dy);
        self.history.push(HistoryAction::MoveItem { index, dx, dy });
        true
    }
}
