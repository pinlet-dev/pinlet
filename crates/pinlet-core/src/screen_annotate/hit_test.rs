//! Pure-Rust hit testing, bounding boxes, and coordinate translation for movable annotations.

use super::{
    AnnotationItem, ArrowAnnotation, CanvasPoint, CanvasRect, FreehandStroke, RectAnnotation,
    TextNote,
};

/// Returns `true` if `item` can be selected and translated by the Move tool.
///
/// Pixel-baked background effects (`Mosaic`, and any future destructive eraser strokes) are
/// strictly excluded so only vector and text overlay annotations can be moved.
pub const fn is_movable_item(item: &AnnotationItem) -> bool {
    match item {
        AnnotationItem::Brush(_)
        | AnnotationItem::Arrow(_)
        | AnnotationItem::Rect(_)
        | AnnotationItem::TextNote(_) => true,
        AnnotationItem::Mosaic(_) | AnnotationItem::EraserStroke(_) => false,
    }
}

/// Hit-tests committed annotations in original desktop image coordinates from top-most to
/// bottom-most (reverse slice order), returning the index of the first movable hit.
///
/// Strictly skips non-movable items such as `Mosaic`.
pub fn hit_test_movable_item(
    items: &[AnnotationItem],
    img_x: f32,
    img_y: f32,
    tolerance: f32,
) -> Option<usize> {
    if !img_x.is_finite() || !img_y.is_finite() {
        return None;
    }
    let tol = if tolerance.is_finite() {
        tolerance.max(0.0)
    } else {
        0.0
    };
    for (index, item) in items.iter().enumerate().rev() {
        let hit = match item {
            AnnotationItem::Brush(stroke) => hit_test_brush(stroke, img_x, img_y, tol),
            AnnotationItem::Arrow(arrow) => hit_test_arrow(arrow, img_x, img_y, tol),
            AnnotationItem::Rect(rect_item) => hit_test_rect(rect_item, img_x, img_y, tol),
            AnnotationItem::TextNote(note) => hit_test_text(note, img_x, img_y, tol),
            AnnotationItem::Mosaic(_) | AnnotationItem::EraserStroke(_) => false,
        };
        if hit {
            return Some(index);
        }
    }
    None
}

/// Hit-tests committed `TextNote` annotations in original desktop image coordinates from
/// top-most to bottom-most (reverse slice order), returning the index of the first text hit.
pub fn hit_test_text_note(
    items: &[AnnotationItem],
    img_x: f32,
    img_y: f32,
    tolerance: f32,
) -> Option<usize> {
    if !img_x.is_finite() || !img_y.is_finite() {
        return None;
    }
    let tol = if tolerance.is_finite() {
        tolerance.max(0.0)
    } else {
        0.0
    };
    for (index, item) in items.iter().enumerate().rev() {
        if let AnnotationItem::TextNote(note) = item {
            if hit_test_text(note, img_x, img_y, tol) {
                return Some(index);
            }
        }
    }
    None
}

/// Computes the axis-aligned bounding box in original desktop image coordinates for any movable
/// annotation item (used for hover/selection dashed bounding outlines).
///
/// Returns `None` for non-movable items (such as `Mosaic`) or degenerate/empty geometry.
pub fn item_bounding_box(item: &AnnotationItem) -> Option<CanvasRect> {
    match item {
        AnnotationItem::Brush(stroke) => brush_bounding_box(stroke),
        AnnotationItem::Arrow(arrow) => arrow_bounding_box(arrow),
        AnnotationItem::Rect(rect_item) => rect_bounding_box(rect_item),
        AnnotationItem::TextNote(note) => text_note_bounding_box(note),
        AnnotationItem::Mosaic(_) | AnnotationItem::EraserStroke(_) => None,
    }
}

/// Translates all geometry coordinates of a movable annotation item by `(dx, dy)` in original
/// desktop image space. Non-movable items (such as `Mosaic`) are untouched.
pub fn translate_item(item: &mut AnnotationItem, dx: f32, dy: f32) {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return;
    }
    match item {
        AnnotationItem::Brush(stroke) => {
            for pt in &mut stroke.points {
                pt.x += dx;
                pt.y += dy;
            }
        }
        AnnotationItem::Arrow(arrow) => {
            arrow.start.x += dx;
            arrow.start.y += dy;
            arrow.end.x += dx;
            arrow.end.y += dy;
        }
        AnnotationItem::Rect(rect_item) => {
            rect_item.rect.x += dx;
            rect_item.rect.y += dy;
        }
        AnnotationItem::TextNote(note) => {
            note.origin.x += dx;
            note.origin.y += dy;
        }
        AnnotationItem::Mosaic(_) | AnnotationItem::EraserStroke(_) => {}
    }
}

fn hit_test_brush(stroke: &FreehandStroke, px: f32, py: f32, tol: f32) -> bool {
    if stroke.points.is_empty() {
        return false;
    }
    let threshold = stroke.width.px() * 0.5 + tol;
    if stroke.points.len() == 1 {
        let pt = stroke.points[0];
        return is_finite_point(pt) && (px - pt.x).hypot(py - pt.y) <= threshold;
    }
    for seg in stroke.points.windows(2) {
        if is_finite_point(seg[0])
            && is_finite_point(seg[1])
            && point_to_segment_distance(px, py, seg[0], seg[1]) <= threshold
        {
            return true;
        }
    }
    false
}

fn hit_test_arrow(arrow: &ArrowAnnotation, px: f32, py: f32, tol: f32) -> bool {
    if !is_finite_point(arrow.start) || !is_finite_point(arrow.end) {
        return false;
    }
    let shaft_threshold = arrow.width.px() * 0.5 + tol;
    if point_to_segment_distance(px, py, arrow.start, arrow.end) <= shaft_threshold {
        return true;
    }
    let Some(geom) = arrow.geometry() else {
        return false;
    };
    if point_in_triangle(px, py, geom.head) {
        return true;
    }
    let [tip, left, right] = geom.head;
    point_to_segment_distance(px, py, tip, left) <= tol
        || point_to_segment_distance(px, py, left, right) <= tol
        || point_to_segment_distance(px, py, right, tip) <= tol
}

fn hit_test_rect(rect_item: &RectAnnotation, px: f32, py: f32, tol: f32) -> bool {
    let r = rect_item.rect;
    if r.is_empty() {
        return false;
    }
    let tl = CanvasPoint::new(r.x, r.y);
    let tr = CanvasPoint::new(r.right(), r.y);
    let br = CanvasPoint::new(r.right(), r.bottom());
    let bl = CanvasPoint::new(r.x, r.bottom());
    let dist = point_to_segment_distance(px, py, tl, tr)
        .min(point_to_segment_distance(px, py, tr, br))
        .min(point_to_segment_distance(px, py, br, bl))
        .min(point_to_segment_distance(px, py, bl, tl));
    dist <= rect_item.width.px() * 0.5 + tol
}

fn hit_test_text(note: &TextNote, px: f32, py: f32, tol: f32) -> bool {
    let Some(bbox) = text_note_bounding_box(note) else {
        return false;
    };
    px >= bbox.x - tol
        && px <= bbox.right() + tol
        && py >= bbox.y - tol
        && py <= bbox.bottom() + tol
}

fn brush_bounding_box(stroke: &FreehandStroke) -> Option<CanvasRect> {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut any = false;
    for &pt in &stroke.points {
        if !is_finite_point(pt) {
            continue;
        }
        any = true;
        min_x = min_x.min(pt.x);
        min_y = min_y.min(pt.y);
        max_x = max_x.max(pt.x);
        max_y = max_y.max(pt.y);
    }
    if !any {
        return None;
    }
    let w = stroke.width.px();
    let half = w * 0.5;
    Some(CanvasRect::new(
        min_x - half,
        min_y - half,
        (max_x - min_x) + w,
        (max_y - min_y) + w,
    ))
}

fn arrow_bounding_box(arrow: &ArrowAnnotation) -> Option<CanvasRect> {
    if !is_finite_point(arrow.start) || !is_finite_point(arrow.end) {
        return None;
    }
    if let Some(geom) = arrow.geometry() {
        let half = geom.shaft_width * 0.5;
        let mut min_x = (geom.shaft_start.x - half).min(geom.shaft_end.x - half);
        let mut min_y = (geom.shaft_start.y - half).min(geom.shaft_end.y - half);
        let mut max_x = (geom.shaft_start.x + half).max(geom.shaft_end.x + half);
        let mut max_y = (geom.shaft_start.y + half).max(geom.shaft_end.y + half);
        for pt in geom.head {
            min_x = min_x.min(pt.x);
            min_y = min_y.min(pt.y);
            max_x = max_x.max(pt.x);
            max_y = max_y.max(pt.y);
        }
        Some(CanvasRect::new(min_x, min_y, max_x - min_x, max_y - min_y))
    } else {
        let w = arrow.width.px();
        let half = w * 0.5;
        let min_x = arrow.start.x.min(arrow.end.x) - half;
        let min_y = arrow.start.y.min(arrow.end.y) - half;
        let max_x = arrow.start.x.max(arrow.end.x) + half;
        let max_y = arrow.start.y.max(arrow.end.y) + half;
        Some(CanvasRect::new(min_x, min_y, max_x - min_x, max_y - min_y))
    }
}

fn rect_bounding_box(rect_item: &RectAnnotation) -> Option<CanvasRect> {
    let r = rect_item.rect;
    if r.is_empty() {
        return None;
    }
    let w = rect_item.width.px();
    let half = w * 0.5;
    Some(CanvasRect::new(r.x - half, r.y - half, r.w + w, r.h + w))
}

fn text_note_bounding_box(note: &TextNote) -> Option<CanvasRect> {
    if note.is_empty()
        || !is_finite_point(note.origin)
        || !note.box_width.is_finite()
        || note.box_width <= 0.0
        || !note.font_size.is_finite()
        || note.font_size <= 0.0
    {
        return None;
    }
    let width = note.box_width;
    let height = estimate_text_height(&note.text, width, note.font_size);
    Some(CanvasRect::new(note.origin.x, note.origin.y, width, height))
}

/// Pure-Rust multiline wrapped text height estimate in original desktop image pixels.
fn estimate_text_height(text: &str, box_width: f32, font_size: f32) -> f32 {
    let max_line_w = box_width.max(font_size);
    let mut total_lines: usize = 0;
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            total_lines += 1;
            continue;
        }
        let mut line_w = 0.0f32;
        let mut lines_in_para = 1usize;
        for ch in paragraph.chars() {
            let advance = if is_wide_glyph(ch) {
                font_size
            } else {
                font_size * 0.58
            };
            if line_w > 0.0 && line_w + advance > max_line_w {
                lines_in_para += 1;
                line_w = advance;
            } else {
                line_w += advance;
            }
        }
        total_lines += lines_in_para;
    }
    let lines = total_lines.max(1) as f32;
    (lines * font_size * 1.35).max(font_size * 1.5)
}

const fn is_wide_glyph(ch: char) -> bool {
    let cp = ch as u32;
    (cp >= 0x1100 && cp <= 0x11ff)
        || (cp >= 0x2e80 && cp <= 0x9fff)
        || (cp >= 0xac00 && cp <= 0xd7af)
        || (cp >= 0xf900 && cp <= 0xfaff)
        || (cp >= 0xfe10 && cp <= 0xfe6f)
        || (cp >= 0xff01 && cp <= 0xff60)
        || (cp >= 0xffe0 && cp <= 0xffe6)
        || cp >= 0x20000
}

fn is_finite_point(pt: CanvasPoint) -> bool {
    pt.x.is_finite() && pt.y.is_finite()
}

fn point_to_segment_distance(px: f32, py: f32, a: CanvasPoint, b: CanvasPoint) -> f32 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let apx = px - a.x;
    let apy = py - a.y;
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 1e-12 {
        return apx.hypot(apy);
    }
    let t = ((apx * abx + apy * aby) / len_sq).clamp(0.0, 1.0);
    let cx = a.x + abx * t;
    let cy = a.y + aby * t;
    (px - cx).hypot(py - cy)
}

fn point_in_triangle(px: f32, py: f32, [a, b, c]: [CanvasPoint; 3]) -> bool {
    let cross = |p1: CanvasPoint, p2: CanvasPoint| {
        (p2.x - p1.x) * (py - p1.y) - (p2.y - p1.y) * (px - p1.x)
    };
    let d1 = cross(a, b);
    let d2 = cross(b, c);
    let d3 = cross(c, a);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}
