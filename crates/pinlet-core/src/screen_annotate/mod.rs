//! Pure Rust state machine and coordinate transforms for static screen magnification
//! and annotation (move, freehand brush, arrow, rectangle, local mosaic, and text notes).

mod export;
mod hit_test;
mod items;
mod mosaic;
#[cfg(test)]
mod move_tests;
mod selection;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod text_tests;
mod viewport;

pub use export::render_viewport_image;
pub use hit_test::{
    hit_test_movable_item, hit_test_text_note, is_movable_item, item_bounding_box, translate_item,
};
pub use items::{
    normalize_text_newlines, resolve_text_box_rect, ActiveMove, AnnotateColor, AnnotateCopyAction,
    AnnotationItem, AnnotationTool, ArrowAnnotation, ArrowGeometry, CanvasPoint, CanvasRect,
    EraserStroke, FreehandStroke, HistoryAction, MosaicAnnotation, RectAnnotation, StrokeWidth,
    TextNote, DEFAULT_MOSAIC_BLOCK_SIZE, DEFAULT_TEXT_BOX_WIDTH_PX, MIN_TEXT_BOX_WIDTH_PX,
    TEXT_CLICK_DRAG_THRESHOLD_PX,
};
pub use mosaic::{
    apply_mosaics_to_monitors, apply_mosaics_to_single_monitor, compute_mosaic_tiles,
    mosaic_intersects_monitor, MosaicTile,
};
pub use viewport::{place_pinned_snapshot_frame, Viewport, MAX_ZOOM, MIN_ZOOM};

use crate::geometry::{PhysPoint, ScreenRect};

/// Complete pure-Rust state machine for static screen magnification and annotation.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenAnnotateState {
    viewport: Viewport,
    tool: AnnotationTool,
    color: AnnotateColor,
    width: StrokeWidth,
    mosaic_block_size: u32,
    items: Vec<AnnotationItem>,
    history: Vec<HistoryAction>,
    selected_item_index: Option<usize>,
    active_item: Option<AnnotationItem>,
    active_text_draft: Option<CanvasRect>,
    active_anchor: Option<CanvasPoint>,
    active_move: Option<ActiveMove>,
}

impl ScreenAnnotateState {
    pub fn new(desktop_bounds: ScreenRect) -> Self {
        Self {
            viewport: Viewport::new(desktop_bounds),
            tool: AnnotationTool::default(),
            color: AnnotateColor::default(),
            width: StrokeWidth::default(),
            mosaic_block_size: DEFAULT_MOSAIC_BLOCK_SIZE,
            items: Vec::new(),
            history: Vec::new(),
            selected_item_index: None,
            active_item: None,
            active_text_draft: None,
            active_anchor: None,
            active_move: None,
        }
    }

    pub const fn viewport(&self) -> &Viewport {
        &self.viewport
    }

    pub const fn tool(&self) -> AnnotationTool {
        self.tool
    }

    /// Returns `true` only when the standalone Screen Color Picker tool is selected.
    pub const fn is_color_picker_active(&self) -> bool {
        matches!(self.tool, AnnotationTool::ColorPicker)
    }

    /// Routes `Ctrl+C`: copies hovered pixel `#RRGGBB` only in `ColorPicker`, and copies the
    /// magnified/annotated image view in every other tool.
    pub const fn ctrl_c_action(&self) -> AnnotateCopyAction {
        if self.is_color_picker_active() {
            AnnotateCopyAction::CopyColor
        } else {
            AnnotateCopyAction::CopyImage
        }
    }

    pub fn set_tool(&mut self, tool: AnnotationTool) {
        if self.tool != tool {
            self.finish_move();
            self.finish_annotation();
            self.selected_item_index = None;
            self.tool = tool;
        }
    }

    pub const fn color(&self) -> AnnotateColor {
        self.color
    }

    pub fn set_color(&mut self, color: AnnotateColor) {
        self.color = color;
    }

    pub const fn width(&self) -> StrokeWidth {
        self.width
    }

    pub fn set_width(&mut self, width: StrokeWidth) {
        self.width = width;
    }

    pub const fn text_font_size(&self) -> f32 {
        self.width.font_size_px()
    }

    pub const fn mosaic_block_size(&self) -> u32 {
        self.mosaic_block_size
    }

    pub fn set_mosaic_block_size(&mut self, block_size: u32) {
        self.mosaic_block_size = block_size.max(1);
    }

    pub fn zoom_at_screen(&mut self, anchor_screen: CanvasPoint, factor: f32) -> bool {
        self.viewport.zoom_at(anchor_screen, factor)
    }

    pub fn zoom_at_phys(&mut self, anchor_phys: PhysPoint, factor: f32) -> bool {
        let screen = self.viewport.phys_to_screen(anchor_phys);
        self.viewport.zoom_at(screen, factor)
    }

    pub fn pan_by(&mut self, dx: f32, dy: f32) -> bool {
        self.viewport.pan_by(dx, dy)
    }

    /// Starts a new annotation using the currently active tool at a canvas-screen coordinate,
    /// converting and storing all coordinates in original desktop image space.
    pub fn begin_annotation_screen(&mut self, screen_point: CanvasPoint) {
        self.finish_move();
        self.finish_annotation();
        self.selected_item_index = None;
        if matches!(
            self.tool,
            AnnotationTool::Move | AnnotationTool::ColorPicker
        ) {
            return;
        }
        let img = self
            .viewport
            .clamp_image_point(self.viewport.screen_to_image(screen_point));
        self.active_anchor = Some(img);
        if self.tool == AnnotationTool::Text {
            self.active_text_draft = Some(CanvasRect::from_points(img, img));
            return;
        }
        self.active_item = Some(match self.tool {
            AnnotationTool::Brush => AnnotationItem::Brush(FreehandStroke {
                color: self.color,
                width: self.width,
                points: vec![img],
            }),
            AnnotationTool::Arrow => AnnotationItem::Arrow(ArrowAnnotation {
                start: img,
                end: img,
                color: self.color,
                width: self.width,
            }),
            AnnotationTool::Rect => AnnotationItem::Rect(RectAnnotation {
                rect: CanvasRect::from_points(img, img),
                color: self.color,
                width: self.width,
            }),
            AnnotationTool::Mosaic => AnnotationItem::Mosaic(MosaicAnnotation::new(
                CanvasRect::from_points(img, img),
                self.mosaic_block_size,
            )),
            AnnotationTool::Eraser => AnnotationItem::EraserStroke(EraserStroke {
                width: self.width,
                points: vec![img],
            }),
            AnnotationTool::Move | AnnotationTool::Text | AnnotationTool::ColorPicker => {
                unreachable!("handled above")
            }
        });
    }

    pub fn begin_annotation_phys(&mut self, phys_point: PhysPoint) {
        let screen = self.viewport.phys_to_screen(phys_point);
        self.begin_annotation_screen(screen);
    }

    /// Updates the in-progress annotation (extending brush points or updating shape preview bounds).
    pub fn update_annotation_screen(&mut self, screen_point: CanvasPoint) -> bool {
        let img = self
            .viewport
            .clamp_image_point(self.viewport.screen_to_image(screen_point));
        let zoom = self.viewport.zoom();
        let anchor = self.active_anchor;
        if let Some(draft) = &mut self.active_text_draft {
            let start = anchor.unwrap_or(CanvasPoint::new(draft.x, draft.y));
            let next = CanvasRect::from_points(start, img);
            if next == *draft {
                return false;
            }
            *draft = next;
            return true;
        }
        let Some(item) = &mut self.active_item else {
            return false;
        };
        match item {
            AnnotationItem::Brush(stroke) => append_freehand_point(&mut stroke.points, img, zoom),
            AnnotationItem::EraserStroke(stroke) => {
                append_freehand_point(&mut stroke.points, img, zoom)
            }
            AnnotationItem::Arrow(arrow) => {
                if (arrow.end.x - img.x).abs() < 1e-4 && (arrow.end.y - img.y).abs() < 1e-4 {
                    return false;
                }
                arrow.end = img;
                true
            }
            AnnotationItem::Rect(rect_item) => {
                let start = anchor.unwrap_or(CanvasPoint::new(rect_item.rect.x, rect_item.rect.y));
                let next = CanvasRect::from_points(start, img);
                if next == rect_item.rect {
                    return false;
                }
                rect_item.rect = next;
                true
            }
            AnnotationItem::Mosaic(mosaic) => {
                let start = anchor.unwrap_or(CanvasPoint::new(mosaic.rect.x, mosaic.rect.y));
                let next = CanvasRect::from_points(start, img);
                if next == mosaic.rect {
                    return false;
                }
                mosaic.rect = next;
                true
            }
            AnnotationItem::TextNote(_) => false,
        }
    }

    pub fn update_annotation_phys(&mut self, phys_point: PhysPoint) -> bool {
        let screen = self.viewport.phys_to_screen(phys_point);
        self.update_annotation_screen(screen)
    }

    /// Finishes an active text-box drag and resolves its image-space bounds (falling back to a
    /// default-width box anchored at the click point when the user only clicked without dragging).
    pub fn finish_text_box_drag(&mut self) -> Option<CanvasRect> {
        let draft = self.active_text_draft.take()?;
        let anchor = self
            .active_anchor
            .take()
            .unwrap_or(CanvasPoint::new(draft.x, draft.y));
        Some(resolve_text_box_rect(
            anchor,
            draft,
            self.viewport.zoom(),
            self.viewport.viewport_size(),
            self.text_font_size(),
        ))
    }

    /// Cancels an in-progress text-box drag draft without modifying `items` or `history`.
    pub fn cancel_text_draft(&mut self) -> bool {
        if self.active_text_draft.take().is_some() {
            self.active_anchor = None;
            true
        } else {
            false
        }
    }

    /// Commits a non-empty text note onto the unified undo stack using the active color and
    /// font-size tier (`18px` / `28px` / `40px`). Returns `false` if the text is empty/whitespace.
    pub fn commit_text_note(
        &mut self,
        origin: CanvasPoint,
        box_width: f32,
        text: impl Into<String>,
    ) -> bool {
        self.commit_text_note_with_style(origin, box_width, text, self.color, self.text_font_size())
    }

    /// Commits a non-empty text note with an explicit color and original-image font size.
    pub fn commit_text_note_with_style(
        &mut self,
        origin: CanvasPoint,
        box_width: f32,
        text: impl Into<String>,
        color: AnnotateColor,
        font_size: f32,
    ) -> bool {
        self.selected_item_index = None;
        let clamped_origin = self.viewport.clamp_image_point(origin);
        let note = TextNote::with_font_size(clamped_origin, box_width, text, color, font_size);
        if note.is_empty() {
            return false;
        }
        self.items.push(AnnotationItem::TextNote(note));
        self.history.push(HistoryAction::AddItem);
        true
    }

    /// Commits the active annotation onto the unified undo stack if it has non-degenerate geometry.
    pub fn finish_annotation(&mut self) -> bool {
        self.active_anchor = None;
        self.active_text_draft = None;
        let Some(item) = self.active_item.take() else {
            return false;
        };
        let min_span = (1.5 / self.viewport.zoom()).min(1.0);
        let valid = match &item {
            AnnotationItem::Brush(stroke) => !stroke.points.is_empty(),
            AnnotationItem::EraserStroke(stroke) => !stroke.points.is_empty(),
            AnnotationItem::Arrow(arrow) => {
                let dx = arrow.end.x - arrow.start.x;
                let dy = arrow.end.y - arrow.start.y;
                dx.hypot(dy) >= min_span
            }
            AnnotationItem::Rect(rect_item) => {
                rect_item.rect.w >= min_span && rect_item.rect.h >= min_span
            }
            AnnotationItem::Mosaic(mosaic) => {
                mosaic.rect.w >= min_span && mosaic.rect.h >= min_span
            }
            AnnotationItem::TextNote(note) => !note.is_empty(),
        };
        if !valid {
            return false;
        }
        self.items.push(item);
        self.history.push(HistoryAction::AddItem);
        true
    }

    /// Undoes the active drag/move (if any) or the most recently committed history action.
    pub fn undo(&mut self) -> bool {
        self.active_anchor = None;
        if self.active_move.take().is_some()
            || self.active_text_draft.take().is_some()
            || self.active_item.take().is_some()
        {
            return true;
        }
        let Some(action) = self.history.pop() else {
            return false;
        };
        match action {
            HistoryAction::AddItem => {
                self.items.pop();
                if self
                    .selected_item_index
                    .is_some_and(|idx| idx >= self.items.len())
                {
                    self.selected_item_index = None;
                }
                true
            }
            HistoryAction::MoveItem { index, dx, dy } => {
                if let Some(item) = self.items.get_mut(index) {
                    translate_item(item, -dx, -dy);
                }
                true
            }
            HistoryAction::DeleteItem { index, item } => {
                let pos = index.min(self.items.len());
                self.items.insert(pos, item);
                if let Some(sel) = &mut self.selected_item_index {
                    if *sel >= pos {
                        *sel += 1;
                    }
                }
                true
            }
        }
    }

    /// Clears all committed and in-progress annotations and resets the undo history.
    pub fn clear(&mut self) -> bool {
        self.active_anchor = None;
        let had = self.active_move.take().is_some()
            || self.active_text_draft.take().is_some()
            || self.active_item.take().is_some()
            || self.selected_item_index.take().is_some()
            || !self.items.is_empty()
            || !self.history.is_empty();
        self.items.clear();
        self.history.clear();
        had
    }

    pub fn can_undo(&self) -> bool {
        self.active_move.is_some()
            || self.active_text_draft.is_some()
            || self.active_item.is_some()
            || !self.history.is_empty()
    }

    pub fn has_items(&self) -> bool {
        self.active_text_draft.is_some() || self.active_item.is_some() || !self.items.is_empty()
    }

    pub fn has_text_notes(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, AnnotationItem::TextNote(_)))
    }

    pub fn has_erasers(&self) -> bool {
        self.all_items()
            .any(|item| matches!(item, AnnotationItem::EraserStroke(_)))
    }

    pub fn items(&self) -> &[AnnotationItem] {
        &self.items
    }

    pub fn history(&self) -> &[HistoryAction] {
        &self.history
    }

    pub fn active_item(&self) -> Option<&AnnotationItem> {
        self.active_item.as_ref()
    }

    pub const fn active_text_draft(&self) -> Option<CanvasRect> {
        self.active_text_draft
    }

    pub const fn active_move(&self) -> Option<ActiveMove> {
        self.active_move
    }

    /// Iterates over all committed annotations followed by the active preview item, if any.
    pub fn all_items(&self) -> impl Iterator<Item = &AnnotationItem> {
        self.items.iter().chain(self.active_item.iter())
    }

    /// Returns all committed mosaic annotations in chronological order.
    pub fn committed_mosaics(&self) -> Vec<MosaicAnnotation> {
        self.items
            .iter()
            .filter_map(|item| match item {
                AnnotationItem::Mosaic(mosaic) => Some(*mosaic),
                _ => None,
            })
            .collect()
    }

    /// Returns committed mosaic annotations occurring before the first committed `EraserStroke`.
    pub fn epoch0_committed_mosaics(&self) -> Vec<MosaicAnnotation> {
        self.items
            .iter()
            .take_while(|item| !matches!(item, AnnotationItem::EraserStroke(_)))
            .filter_map(|item| match item {
                AnnotationItem::Mosaic(mosaic) => Some(*mosaic),
                _ => None,
            })
            .collect()
    }
}

fn append_freehand_point(points: &mut Vec<CanvasPoint>, img: CanvasPoint, zoom: f32) -> bool {
    let min_img_dist = 0.75 / zoom;
    let min_dist_sq = min_img_dist * min_img_dist;
    if let Some(last) = points.last() {
        let dx = img.x - last.x;
        let dy = img.y - last.y;
        if dx * dx + dy * dy < min_dist_sq {
            return false;
        }
    }
    points.push(img);
    true
}
