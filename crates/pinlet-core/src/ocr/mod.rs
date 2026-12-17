//! Pure-Rust color picker formatting, pixel sampling, and offline OCR word selection.
//!
//! All OCR bounding boxes are stored in original virtual-desktop image coordinates
//! (`[0, desktop.w] × [0, desktop.h]` relative to `desktop_bounds.origin()`), so hit-testing
//! and highlight geometry stay exact regardless of monitor offsets, DPI, zoom, or pan.

#[cfg(test)]
mod tests;

use std::cmp::Ordering;

use crate::{
    config::OcrHoldModifier,
    geometry::{PhysPoint, ScreenRect},
    image::CpuImage,
};

/// Active capture mode selectable on the `Ctrl+Alt+P` mode switcher bar.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum CaptureMode {
    #[default]
    Screenshot,
    OcrRegion,
    RecordRegion,
    RecordFullScreen,
}

/// An axis-aligned floating-point rectangle in virtual-desktop image coordinates.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn is_empty(self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    pub fn contains_point(self, x: f32, y: f32) -> bool {
        !self.is_empty()
            && x.is_finite()
            && y.is_finite()
            && x >= self.x
            && x <= self.right()
            && y >= self.y
            && y <= self.bottom()
    }
}

/// Formats an RGB triple as uppercase `#RRGGBB`.
pub fn format_hex_color(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Formats an RGB triple as `R, G, B`.
pub fn format_rgb_color(r: u8, g: u8, b: u8) -> String {
    format!("{r}, {g}, {b}")
}

/// Samples a single RGB pixel from a top-down BGRA8 `CpuImage` at image-local coordinates.
pub fn sample_cpu_image_rgb(image: &CpuImage, local_x: u32, local_y: u32) -> Option<(u8, u8, u8)> {
    if local_x >= image.size.w || local_y >= image.size.h {
        return None;
    }
    let row_start = (local_y as usize).checked_mul(image.stride)?;
    let pixel_offset = (local_x as usize).checked_mul(4)?;
    let idx = row_start.checked_add(pixel_offset)?;
    let pixel = image.data.get(idx..idx + 4)?;
    // CpuImage stores top-down BGRA8.
    Some((pixel[2], pixel[1], pixel[0]))
}

/// Samples a single RGB pixel at a virtual-desktop physical point across frozen monitor frames.
pub fn sample_desktop_rgb(
    sources: &[(ScreenRect, &CpuImage)],
    phys: PhysPoint,
) -> Option<(u8, u8, u8)> {
    for &(bounds, image) in sources {
        if bounds.contains_point(phys) {
            let local_x = (phys.x - bounds.x) as u32;
            let local_y = (phys.y - bounds.y) as u32;
            return sample_cpu_image_rgb(image, local_x, local_y);
        }
    }
    None
}

/// Samples a single RGB pixel at desktop-origin-relative image coordinates `(img_x, img_y)`.
pub fn sample_desktop_image_rgb(
    desktop: ScreenRect,
    sources: &[(ScreenRect, &CpuImage)],
    img_x: f32,
    img_y: f32,
) -> Option<(u8, u8, u8)> {
    if !img_x.is_finite() || !img_y.is_finite() {
        return None;
    }
    let ix = img_x.floor() as i32;
    let iy = img_y.floor() as i32;
    let phys = PhysPoint {
        x: desktop.x.saturating_add(ix),
        y: desktop.y.saturating_add(iy),
    };
    sample_desktop_rgb(sources, phys)
}

/// A single OCR-recognized word box in original virtual-desktop image coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct OcrWordBox {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl OcrWordBox {
    pub fn new(text: impl Into<String>, x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            text: text.into(),
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn rect(&self) -> RectF {
        RectF::new(self.x, self.y, self.width, self.height)
    }

    pub fn contains_point(&self, img_x: f32, img_y: f32) -> bool {
        self.rect().contains_point(img_x, img_y)
    }
}

/// A line of OCR-recognized words in original virtual-desktop image coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OcrLineBox {
    pub words: Vec<OcrWordBox>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl OcrLineBox {
    /// Builds a line box and automatically derives its enclosing bounding rectangle from `words`.
    pub fn from_words(words: Vec<OcrWordBox>) -> Self {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for w in &words {
            if w.width > 0.0 && w.height > 0.0 {
                min_x = min_x.min(w.x);
                min_y = min_y.min(w.y);
                max_x = max_x.max(w.right());
                max_y = max_y.max(w.bottom());
            }
        }
        if !min_x.is_finite() {
            return Self {
                words,
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            };
        }
        Self {
            words,
            x: min_x,
            y: min_y,
            width: (max_x - min_x).max(0.0),
            height: (max_y - min_y).max(0.0),
        }
    }

    pub fn rect(&self) -> RectF {
        RectF::new(self.x, self.y, self.width, self.height)
    }
}

/// Returns `(line_index, word_index)` if `(img_x, img_y)` lies inside any OCR word bounding box.
pub fn hit_test_ocr_word(lines: &[OcrLineBox], img_x: f32, img_y: f32) -> Option<(usize, usize)> {
    if !img_x.is_finite() || !img_y.is_finite() {
        return None;
    }
    for (line_idx, line) in lines.iter().enumerate() {
        for (word_idx, word) in line.words.iter().enumerate() {
            if !word.text.is_empty() && word.contains_point(img_x, img_y) {
                return Some((line_idx, word_idx));
            }
        }
    }
    None
}

/// Returns `true` only when `ScreenAnnotate` OCR text selection is allowed:
/// the configured hold modifier (`Alt` / `Shift`) must be held, `Space` pan must be inactive,
/// and no live text-box editor may be open.
pub const fn screen_annotate_ocr_active(
    configured: OcrHoldModifier,
    alt_down: bool,
    shift_down: bool,
    space_down: bool,
    text_editor_active: bool,
) -> bool {
    !space_down && !text_editor_active && configured.is_held(alt_down, shift_down)
}

/// Hit-tests OCR words in `ScreenAnnotate` strictly under the configured hold modifier.
///
/// Always returns `None` when the configured hold modifier is not pressed, when `Space` panning
/// is active, or while editing a text annotation—preventing `IDC_IBEAM` / text-selection conflicts
/// with Move, Brush, Shapes, Text, Eraser, or Color Picker tools.
#[allow(clippy::too_many_arguments)]
pub fn hit_test_screen_annotate_ocr(
    lines: &[OcrLineBox],
    img_x: f32,
    img_y: f32,
    configured: OcrHoldModifier,
    alt_down: bool,
    shift_down: bool,
    space_down: bool,
    text_editor_active: bool,
) -> Option<(usize, usize)> {
    if !screen_annotate_ocr_active(
        configured,
        alt_down,
        shift_down,
        space_down,
        text_editor_active,
    ) {
        return None;
    }
    hit_test_ocr_word(lines, img_x, img_y)
}

/// Selects all OCR words intersected by the drag span `(start_x, start_y) -> (end_x, end_y)`.
///
/// Supports both single-line horizontal sweeps (including zero-height drags) and multi-line box
/// selections. Matched words are ordered top-to-bottom, left-to-right:
/// - Adjacent non-CJK words on the same line are separated by a single ASCII space.
/// - Adjacent CJK characters / CJK punctuation are concatenated directly without spaces.
/// - Separate lines are joined with `\r\n`.
pub fn select_ocr_words_in_drag(
    lines: &[OcrLineBox],
    start_x: f32,
    start_y: f32,
    end_x: f32,
    end_y: f32,
) -> (Vec<RectF>, String) {
    if !start_x.is_finite() || !start_y.is_finite() || !end_x.is_finite() || !end_y.is_finite() {
        return (Vec::new(), String::new());
    }
    let min_x = start_x.min(end_x);
    let max_x = start_x.max(end_x);
    let min_y = start_y.min(end_y);
    let max_y = start_y.max(end_y);

    collect_reading_order(lines, |w| {
        w.x <= max_x && w.right() >= min_x && w.y <= max_y && w.bottom() >= min_y
    })
}

/// Formats all non-empty OCR lines in top-to-bottom, left-to-right reading order using the
/// standard CJK/Latin spacing rules and `\r\n` line breaks.
pub fn format_ocr_lines(lines: &[OcrLineBox]) -> String {
    collect_reading_order(lines, |_| true).1
}

/// Extracts OCR text covered by a `CaptureMode::OcrRegion` virtual-desktop rectangle `region`.
///
/// Uses strict positive-area overlap in original desktop image coordinates so adjacent lines that
/// only touch the outer rectangle border are excluded, while formatting matched words in top-to-
/// bottom, left-to-right reading order with `\r\n` line breaks.
pub fn extract_ocr_text_in_rect(
    lines: &[OcrLineBox],
    desktop_bounds: ScreenRect,
    region: ScreenRect,
) -> String {
    if region.is_empty() || lines.is_empty() {
        return String::new();
    }
    let min_x = (i64::from(region.x) - i64::from(desktop_bounds.x)) as f32;
    let min_y = (i64::from(region.y) - i64::from(desktop_bounds.y)) as f32;
    let max_x = min_x + region.w as f32;
    let max_y = min_y + region.h as f32;
    collect_reading_order(lines, |w| {
        w.x < max_x && w.right() > min_x && w.y < max_y && w.bottom() > min_y
    })
    .1
}

fn collect_reading_order(
    lines: &[OcrLineBox],
    predicate: impl Fn(&OcrWordBox) -> bool,
) -> (Vec<RectF>, String) {
    let mut matched_lines: Vec<(f32, f32, Vec<&OcrWordBox>)> = Vec::new();
    for line in lines {
        let mut words: Vec<&OcrWordBox> = line
            .words
            .iter()
            .filter(|w| !w.text.is_empty() && w.width > 0.0 && w.height > 0.0 && predicate(w))
            .collect();
        if words.is_empty() {
            continue;
        }
        words.sort_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));
        let avg_center_y =
            words.iter().map(|w| w.y + w.height * 0.5).sum::<f32>() / words.len() as f32;
        let left_x = words[0].x;
        matched_lines.push((avg_center_y, left_x, words));
    }

    matched_lines.sort_by(|a, b| match a.0.total_cmp(&b.0) {
        Ordering::Equal => a.1.total_cmp(&b.1),
        other => other,
    });

    let mut rects = Vec::new();
    let mut text = String::new();
    for (line_pos, (_, _, words)) in matched_lines.into_iter().enumerate() {
        if line_pos > 0 {
            text.push_str("\r\n");
        }
        let mut prev_text: Option<&str> = None;
        for word in words {
            rects.push(word.rect());
            if let Some(prev) = prev_text {
                if needs_space_between(prev, &word.text) {
                    text.push(' ');
                }
            }
            text.push_str(&word.text);
            prev_text = Some(&word.text);
        }
    }

    (rects, text)
}

fn needs_space_between(prev: &str, next: &str) -> bool {
    let (Some(last), Some(first)) = (prev.chars().last(), next.chars().next()) else {
        return false;
    };
    if last.is_whitespace() || first.is_whitespace() {
        return false;
    }
    if is_cjk_no_space(last) || is_cjk_no_space(first) {
        return false;
    }
    if matches!(first, ',' | '.' | ';' | ':' | '!' | '?' | ')' | ']' | '}') {
        return false;
    }
    if matches!(last, '(' | '[' | '{') {
        return false;
    }
    true
}

fn is_cjk_no_space(c: char) -> bool {
    matches!(
        c as u32,
        0x3000..=0x303F // CJK Symbols and Punctuation
        | 0x3040..=0x30FF // Hiragana & Katakana
        | 0x31F0..=0x31FF // Katakana Phonetic Extensions
        | 0x3400..=0x4DBF // CJK Unified Ideographs Extension A
        | 0x4E00..=0x9FFF // CJK Unified Ideographs
        | 0xF900..=0xFAFF // CJK Compatibility Ideographs
        | 0xFF00..=0xFFEF // Halfwidth and Fullwidth Forms
        | 0x20000..=0x2FA1F // CJK Unified Ideographs Extensions B-F & Compatibility
    )
}
