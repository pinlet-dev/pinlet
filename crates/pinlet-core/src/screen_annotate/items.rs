//! Pure-Rust annotation primitives, tool presets, arrow/rectangle geometry, and text notes.

/// Built-in annotation tools for the static screen magnify & annotate overlay.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum AnnotationTool {
    Move,
    #[default]
    Brush,
    Arrow,
    Rect,
    Mosaic,
    Text,
    Eraser,
    ColorPicker,
}

impl AnnotationTool {
    pub const ALL: [Self; 8] = [
        Self::Move,
        Self::Brush,
        Self::Arrow,
        Self::Rect,
        Self::Mosaic,
        Self::Text,
        Self::Eraser,
        Self::ColorPicker,
    ];
}

/// Action dispatched when pressing `Ctrl+C` in the static screen magnify & annotate overlay.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AnnotateCopyAction {
    /// Copy the hovered pixel's `#RRGGBB` value and exit (only in `AnnotationTool::ColorPicker`).
    CopyColor,
    /// Copy the current magnified and annotated view as an image.
    CopyImage,
}

/// Default block size in original desktop pixels for local mosaic redaction.
pub const DEFAULT_MOSAIC_BLOCK_SIZE: u32 = 14;
/// Default text-box width in screen pixels when created by a single click without dragging.
pub const DEFAULT_TEXT_BOX_WIDTH_PX: f32 = 260.0;
/// Minimum text-box width in screen pixels so typed glyphs remain legible.
pub const MIN_TEXT_BOX_WIDTH_PX: f32 = 80.0;
/// Screen-pixel drag span below which a text-tool mouse press/release is treated as a light click.
pub const TEXT_CLICK_DRAG_THRESHOLD_PX: f32 = 10.0;

/// Built-in 9-color annotation palette (defaults to Red).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum AnnotateColor {
    #[default]
    Red,
    Orange,
    Yellow,
    Green,
    Cyan,
    Blue,
    Purple,
    Black,
    White,
}

impl AnnotateColor {
    pub const ALL: [Self; 9] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Cyan,
        Self::Blue,
        Self::Purple,
        Self::Black,
        Self::White,
    ];

    pub const fn rgb8(self) -> [u8; 3] {
        match self {
            Self::Red => [0xef, 0x44, 0x44],
            Self::Orange => [0xf9, 0x73, 0x16],
            Self::Yellow => [0xea, 0xb3, 0x08],
            Self::Green => [0x22, 0xc5, 0x5e],
            Self::Cyan => [0x06, 0xb6, 0xd4],
            Self::Blue => [0x3b, 0x82, 0xf6],
            Self::Purple => [0xa8, 0x55, 0xf7],
            Self::Black => [0x00, 0x00, 0x00],
            Self::White => [0xff, 0xff, 0xff],
        }
    }

    pub const fn bgra8(self) -> [u8; 4] {
        let [r, g, b] = self.rgb8();
        [b, g, r, 0xff]
    }
}

/// 3-level stroke thickness presets (defaults to Medium 4px).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum StrokeWidth {
    Thin,
    #[default]
    Medium,
    Thick,
}

impl StrokeWidth {
    pub const ALL: [Self; 3] = [Self::Thin, Self::Medium, Self::Thick];

    pub const fn px(self) -> f32 {
        match self {
            Self::Thin => 2.0,
            Self::Medium => 4.0,
            Self::Thick => 8.0,
        }
    }

    /// Font size in original desktop image pixels for text-box annotations (`18px` / `28px` / `40px`).
    pub const fn font_size_px(self) -> f32 {
        match self {
            Self::Thin => 18.0,
            Self::Medium => 28.0,
            Self::Thick => 40.0,
        }
    }

    /// Brush diameter in original desktop image pixels for eraser strokes (`8px` / `16px` / `32px`).
    pub const fn eraser_diameter_px(self) -> f32 {
        match self {
            Self::Thin => 8.0,
            Self::Medium => 16.0,
            Self::Thick => 32.0,
        }
    }
}

/// Floating-point 2D point in either canvas-screen or original-image pixel coordinates.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CanvasPoint {
    pub x: f32,
    pub y: f32,
}

impl CanvasPoint {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Normalized axis-aligned rectangle in original desktop image coordinates (`w >= 0`, `h >= 0`).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CanvasRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl CanvasRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Normalizes two opposite drag corners (supporting any drag direction) into a non-negative rect.
    pub fn from_points(a: CanvasPoint, b: CanvasPoint) -> Self {
        let min_x = a.x.min(b.x);
        let min_y = a.y.min(b.y);
        let max_x = a.x.max(b.x);
        let max_y = a.y.max(b.y);
        Self {
            x: min_x,
            y: min_y,
            w: (max_x - min_x).max(0.0),
            h: (max_y - min_y).max(0.0),
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn is_empty(self) -> bool {
        !self.x.is_finite()
            || !self.y.is_finite()
            || !self.w.is_finite()
            || !self.h.is_finite()
            || self.w <= 0.0
            || self.h <= 0.0
    }
}

/// Freehand brush stroke stored in original desktop image coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct FreehandStroke {
    pub color: AnnotateColor,
    pub width: StrokeWidth,
    pub points: Vec<CanvasPoint>,
}

/// Freehand eraser stroke stored in original desktop image coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct EraserStroke {
    pub width: StrokeWidth,
    pub points: Vec<CanvasPoint>,
}

/// Computed shaft endpoints and filled triangular arrowhead vertices in original image coordinates.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ArrowGeometry {
    pub shaft_start: CanvasPoint,
    pub shaft_end: CanvasPoint,
    pub shaft_width: f32,
    /// `[tip, left_wing, right_wing]`
    pub head: [CanvasPoint; 3],
}

/// Directional arrow stored in original desktop image coordinates.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ArrowAnnotation {
    pub start: CanvasPoint,
    pub end: CanvasPoint,
    pub color: AnnotateColor,
    pub width: StrokeWidth,
}

impl ArrowAnnotation {
    /// Computes the shaft segment and plump triangular arrowhead vertices in image space.
    /// Returns `None` if `start` and `end` coincide or contain non-finite coordinates.
    pub fn geometry(&self) -> Option<ArrowGeometry> {
        if !self.start.x.is_finite()
            || !self.start.y.is_finite()
            || !self.end.x.is_finite()
            || !self.end.y.is_finite()
        {
            return None;
        }
        let dx = self.end.x - self.start.x;
        let dy = self.end.y - self.start.y;
        let len = dx.hypot(dy);
        if !len.is_finite() || len < 1e-3 {
            return None;
        }
        let ux = dx / len;
        let uy = dy / len;
        let nx = -uy;
        let ny = ux;

        let stroke_px = self.width.px();
        let desired_head_len = stroke_px * 3.6 + 8.0;
        let head_len = desired_head_len.min(len * 0.65);
        let head_half_w = (head_len * 0.44).max((stroke_px * 1.1).min(len * 0.45));
        let shaft_width = stroke_px.min(head_half_w * 0.9).max(0.5);

        let base_x = self.end.x - ux * head_len;
        let base_y = self.end.y - uy * head_len;
        let left_wing = CanvasPoint::new(base_x + nx * head_half_w, base_y + ny * head_half_w);
        let right_wing = CanvasPoint::new(base_x - nx * head_half_w, base_y - ny * head_half_w);

        // Tuck shaft end slightly inside the triangle base so no anti-aliasing seam appears.
        let shaft_inset = head_len * 0.85;
        let shaft_end =
            CanvasPoint::new(self.end.x - ux * shaft_inset, self.end.y - uy * shaft_inset);

        Some(ArrowGeometry {
            shaft_start: self.start,
            shaft_end,
            shaft_width,
            head: [self.end, left_wing, right_wing],
        })
    }
}

/// Hollow rectangle outline stored in normalized original desktop image coordinates.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RectAnnotation {
    pub rect: CanvasRect,
    pub color: AnnotateColor,
    pub width: StrokeWidth,
}

/// Local pixel-block mean mosaic redaction area stored in original desktop image coordinates.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MosaicAnnotation {
    pub rect: CanvasRect,
    pub block_size: u32,
}

impl MosaicAnnotation {
    pub fn new(rect: CanvasRect, block_size: u32) -> Self {
        Self {
            rect,
            block_size: block_size.max(1),
        }
    }
}

/// Committed multiline text annotation stored in original desktop image coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct TextNote {
    pub origin: CanvasPoint,
    pub box_width: f32,
    pub text: String,
    pub color: AnnotateColor,
    pub font_size: f32,
}

impl TextNote {
    /// Creates a text annotation whose font size is linked to the active `StrokeWidth` preset.
    pub fn new(
        origin: CanvasPoint,
        box_width: f32,
        text: impl Into<String>,
        color: AnnotateColor,
        width: StrokeWidth,
    ) -> Self {
        Self::with_font_size(origin, box_width, text, color, width.font_size_px())
    }

    /// Creates a text annotation with an explicit original-image pixel font size.
    pub fn with_font_size(
        origin: CanvasPoint,
        box_width: f32,
        text: impl Into<String>,
        color: AnnotateColor,
        font_size: f32,
    ) -> Self {
        Self {
            origin,
            box_width: if box_width.is_finite() {
                box_width.max(1.0)
            } else {
                DEFAULT_TEXT_BOX_WIDTH_PX
            },
            text: normalize_text_newlines(&text.into()),
            color,
            font_size: if font_size.is_finite() && font_size > 0.0 {
                font_size
            } else {
                StrokeWidth::default().font_size_px()
            },
        }
    }

    /// Returns `true` if the note contains no non-whitespace characters.
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// Normalizes `\r\n` and bare `\r` line breaks into `\n` for consistent rendering.
pub fn normalize_text_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Resolves a text-box drag rectangle (or light click) in original image coordinates into a
/// non-empty box rect clamped inside `[0, canvas_w] × [0, canvas_h]`.
pub fn resolve_text_box_rect(
    anchor_img: CanvasPoint,
    draft_img: CanvasRect,
    zoom: f32,
    canvas_size: (f32, f32),
    font_size_img: f32,
) -> CanvasRect {
    let zoom = if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    };
    let (canvas_w, canvas_h) = (canvas_size.0.max(1.0), canvas_size.1.max(1.0));
    let font = if font_size_img.is_finite() && font_size_img > 0.0 {
        font_size_img
    } else {
        StrokeWidth::default().font_size_px()
    };
    let min_w = (MIN_TEXT_BOX_WIDTH_PX / zoom).max(font * 2.5).min(canvas_w);
    let min_h = (font * 1.65).max(36.0 / zoom).min(canvas_h);
    let default_w = (DEFAULT_TEXT_BOX_WIDTH_PX / zoom).max(min_w).min(canvas_w);
    let default_h = (font * 2.2).max(min_h).min(canvas_h);

    let dragged = draft_img.w * zoom >= TEXT_CLICK_DRAG_THRESHOLD_PX
        || draft_img.h * zoom >= TEXT_CLICK_DRAG_THRESHOLD_PX;

    let (mut x, mut y, mut w, mut h) = if dragged {
        (
            draft_img.x,
            draft_img.y,
            draft_img.w.max(min_w).min(canvas_w),
            draft_img.h.max(min_h).min(canvas_h),
        )
    } else {
        (anchor_img.x, anchor_img.y, default_w, default_h)
    };

    if !x.is_finite() {
        x = 0.0;
    }
    if !y.is_finite() {
        y = 0.0;
    }
    let avail_w = (canvas_w - x).max(0.0);
    if w > avail_w {
        if avail_w >= min_w {
            w = avail_w;
        } else {
            w = w.min(canvas_w);
            x = (canvas_w - w).max(0.0);
        }
    }
    let avail_h = (canvas_h - y).max(0.0);
    if h > avail_h {
        if avail_h >= min_h {
            h = avail_h;
        } else {
            h = h.min(canvas_h);
            y = (canvas_h - h).max(0.0);
        }
    }
    CanvasRect::new(x.clamp(0.0, canvas_w), y.clamp(0.0, canvas_h), w, h)
}

/// Unified chronological annotation item stored on the undo stack in original desktop coordinates.
#[derive(Clone, Debug, PartialEq)]
pub enum AnnotationItem {
    Brush(FreehandStroke),
    Arrow(ArrowAnnotation),
    Rect(RectAnnotation),
    Mosaic(MosaicAnnotation),
    TextNote(TextNote),
    EraserStroke(EraserStroke),
}

/// Reversible action recorded on the unified screen-annotation undo stack.
#[derive(Clone, Debug, PartialEq)]
pub enum HistoryAction {
    /// Appended a new annotation item to the end of `items`.
    AddItem,
    /// Translated `items[index]` by `(dx, dy)` in original desktop image coordinates.
    MoveItem { index: usize, dx: f32, dy: f32 },
    /// Removed `items[index]` and preserved `item` so undo can restore it in place.
    DeleteItem { index: usize, item: AnnotationItem },
}

/// In-progress move drag state stored in original desktop image coordinates.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ActiveMove {
    pub index: usize,
    pub anchor: CanvasPoint,
    pub current_dx: f32,
    pub current_dy: f32,
}
