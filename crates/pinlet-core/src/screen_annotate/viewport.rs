//! Zoom-and-pan viewport coordinate transforms over a virtual desktop canvas.

use crate::geometry::{PhysPoint, PhysSize, ScreenRect};

use super::CanvasPoint;

/// Minimum viewport zoom scale (1.0x native resolution).
pub const MIN_ZOOM: f32 = 1.0;
/// Maximum viewport zoom scale (8.0x magnification).
pub const MAX_ZOOM: f32 = 8.0;

/// Zoom-and-pan viewport transform over a virtual desktop canvas.
///
/// Mapping between original image space `(ix, iy)` and canvas-screen space `(sx, sy)`:
/// - `sx = ix * zoom + pan_x`
/// - `sy = iy * zoom + pan_y`
/// - `ix = (sx - pan_x) / zoom`
/// - `iy = (sy - pan_y) / zoom`
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Viewport {
    desktop_bounds: ScreenRect,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
}

impl Viewport {
    pub fn new(desktop_bounds: ScreenRect) -> Self {
        Self {
            desktop_bounds,
            zoom: MIN_ZOOM,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }

    pub const fn desktop_bounds(&self) -> ScreenRect {
        self.desktop_bounds
    }

    pub const fn zoom(&self) -> f32 {
        self.zoom
    }

    pub const fn pan(&self) -> (f32, f32) {
        (self.pan_x, self.pan_y)
    }

    pub fn viewport_size(&self) -> (f32, f32) {
        (self.desktop_bounds.w as f32, self.desktop_bounds.h as f32)
    }

    /// Converts a virtual-desktop physical coordinate into canvas-screen coordinates
    /// relative to `desktop_bounds.origin()`.
    pub fn phys_to_screen(&self, point: PhysPoint) -> CanvasPoint {
        CanvasPoint::new(
            (point.x - self.desktop_bounds.x) as f32,
            (point.y - self.desktop_bounds.y) as f32,
        )
    }

    /// Converts a canvas-screen coordinate back into virtual-desktop physical coordinates.
    pub fn screen_to_phys(&self, point: CanvasPoint) -> PhysPoint {
        PhysPoint {
            x: self.desktop_bounds.x.saturating_add(point.x.round() as i32),
            y: self.desktop_bounds.y.saturating_add(point.y.round() as i32),
        }
    }

    /// Converts a canvas-screen point into original desktop image coordinates.
    pub fn screen_to_image(&self, screen: CanvasPoint) -> CanvasPoint {
        CanvasPoint::new(
            (screen.x - self.pan_x) / self.zoom,
            (screen.y - self.pan_y) / self.zoom,
        )
    }

    /// Converts an original desktop image point into canvas-screen coordinates.
    pub fn image_to_screen(&self, image: CanvasPoint) -> CanvasPoint {
        CanvasPoint::new(
            image.x * self.zoom + self.pan_x,
            image.y * self.zoom + self.pan_y,
        )
    }

    /// Converts a virtual-desktop physical point directly to original image coordinates.
    pub fn phys_to_image(&self, point: PhysPoint) -> CanvasPoint {
        self.screen_to_image(self.phys_to_screen(point))
    }

    /// Converts an original image point directly to virtual-desktop physical coordinates.
    pub fn image_to_phys(&self, image: CanvasPoint) -> PhysPoint {
        self.screen_to_phys(self.image_to_screen(image))
    }

    /// Zooms by a multiplicative `factor` while keeping the image point under `anchor_screen`
    /// stationary (subject to viewport edge clamping). Returns `true` if the transform changed.
    pub fn zoom_at(&mut self, anchor_screen: CanvasPoint, factor: f32) -> bool {
        if !factor.is_finite()
            || factor <= 0.0
            || !anchor_screen.x.is_finite()
            || !anchor_screen.y.is_finite()
        {
            return false;
        }
        let new_zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if (new_zoom - self.zoom).abs() < 1e-6 {
            return false;
        }
        let anchor_img = self.screen_to_image(anchor_screen);
        self.zoom = new_zoom;
        self.pan_x = anchor_screen.x - anchor_img.x * new_zoom;
        self.pan_y = anchor_screen.y - anchor_img.y * new_zoom;
        self.clamp_pan();
        true
    }

    /// Pans the viewport by screen-pixel deltas `(dx, dy)`, clamping so the frozen desktop
    /// never leaves the visible canvas area. Returns `true` if the pan offset changed.
    pub fn pan_by(&mut self, dx: f32, dy: f32) -> bool {
        if !dx.is_finite() || !dy.is_finite() {
            return false;
        }
        let prev = (self.pan_x, self.pan_y);
        self.pan_x += dx;
        self.pan_y += dy;
        self.clamp_pan();
        (self.pan_x - prev.0).abs() > 1e-6 || (self.pan_y - prev.1).abs() > 1e-6
    }

    /// Clamps an image point within the desktop canvas bounds `[0, W] × [0, H]`.
    pub fn clamp_image_point(&self, point: CanvasPoint) -> CanvasPoint {
        let (w, h) = self.viewport_size();
        CanvasPoint::new(point.x.clamp(0.0, w), point.y.clamp(0.0, h))
    }

    fn clamp_pan(&mut self) {
        let (w, h) = self.viewport_size();
        let min_x = (w * (1.0 - self.zoom)).min(0.0);
        let min_y = (h * (1.0 - self.zoom)).min(0.0);
        self.pan_x = self.pan_x.clamp(min_x, 0.0);
        self.pan_y = self.pan_y.clamp(min_y, 0.0);
    }
}

/// Computes a centered, aspect-preserving desktop frame for pinning a full-screen
/// annotated snapshot as a movable/resizable topmost widget.
pub fn place_pinned_snapshot_frame(work_area: ScreenRect, image_size: PhysSize) -> ScreenRect {
    if image_size.is_empty() || work_area.is_empty() {
        return ScreenRect::new(work_area.x, work_area.y, image_size.w, image_size.h);
    }
    let max_w = ((work_area.w as f32) * 0.65).round().max(160.0);
    let max_h = ((work_area.h as f32) * 0.65).round().max(120.0);
    let scale = (max_w / image_size.w as f32)
        .min(max_h / image_size.h as f32)
        .min(1.0);
    let w = ((image_size.w as f32) * scale).round().max(1.0) as u32;
    let h = ((image_size.h as f32) * scale).round().max(1.0) as u32;
    let x = work_area.x + ((work_area.w.saturating_sub(w)) / 2) as i32;
    let y = work_area.y + ((work_area.h.saturating_sub(h)) / 2) as i32;
    ScreenRect::new(x, y, w, h)
}
