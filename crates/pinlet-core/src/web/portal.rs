use crate::{
    geometry::{PhysPoint, PhysSize, ScreenRect},
    widget::ResizeEdge,
};

use super::{
    clip::{finite_or, MIN_REGION},
    ClipStrategy, CssPoint, CssRect, SourceViewport,
};

pub const K_MIN: f32 = 0.25;
pub const K_ABS_MAX: f32 = 8.0;
pub const MAX_PORTAL_PIXELS: u64 = 24_000_000;
pub const MAX_PORTAL_SIDE: u32 = 16_384;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DegradeReason {
    TooLarge,
    KClamped,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PortalInput {
    pub viewport: SourceViewport,
    pub region: CssRect,
    pub client: PhysSize,
    pub strategy: ClipStrategy,
    pub live: bool,
    pub committed_k: Option<f32>,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PortalGeometry {
    pub k: f32,
    pub render_k: f32,
    pub visual_scale: f32,
    pub bounds: PhysSize,
    pub offset: PhysPoint,
    pub clip: ScreenRect,
    pub css_translate: CssPoint,
    pub zoom_fallback: Option<f32>,
    pub degrade: Option<DegradeReason>,
}

impl PortalGeometry {
    /// Selects the fallback with an explicit host monitor scale.
    pub fn with_zoom_fallback(mut self, monitor_scale: f32) -> Self {
        if monitor_scale.is_finite() && monitor_scale > 0.0 {
            self.zoom_fallback = Some((self.render_k / monitor_scale).clamp(0.25, 5.0));
        }
        self
    }
}

pub fn compute(inp: &PortalInput) -> PortalGeometry {
    let viewport = bounded_viewport(inp.viewport);
    let region = inp.region.clamp_inside(&viewport);
    let k = k_for_frame(&region, inp.client.w);
    let raster_k = if inp.live {
        inp.committed_k
            .filter(|k| k.is_finite() && *k > 0.0)
            .unwrap_or(k)
    } else {
        k
    };
    let vw = f64::from(viewport.width_css);
    let vh = f64::from(viewport.height_css);
    let size_cap = ((f64::from(MAX_PORTAL_SIDE) / vw.max(vh))
        .min((MAX_PORTAL_PIXELS as f64 / (vw * vh)).sqrt())) as f32;
    let requested_raster_k = raster_k.clamp(K_MIN, K_ABS_MAX.min(size_cap));
    let (render_k, bounds) = fit_pixel_budget(requested_raster_k, vw, vh);
    let offset_x = snap_offset(region.x, render_k);
    let offset_y = snap_offset(region.y, render_k);
    let degrade = if inp.live || render_k == k {
        None
    } else if (k > size_cap && size_cap <= K_ABS_MAX) || render_k < requested_raster_k {
        Some(DegradeReason::TooLarge)
    } else {
        Some(DegradeReason::KClamped)
    };
    PortalGeometry {
        k,
        render_k,
        visual_scale: k / render_k,
        bounds,
        offset: PhysPoint {
            x: offset_x,
            y: offset_y,
        },
        clip: ScreenRect::new(0, 0, inp.client.w, inp.client.h),
        css_translate: CssPoint {
            x: -region.x,
            y: -region.y,
        },
        zoom_fallback: None,
        degrade,
    }
}

/// Computes DirectComposition visual transform and clip while keeping WebView2's logical
/// viewport size and `ZoomFactor` permanently locked (zero responsive reflow on resize).
///
/// The visual scale is `s = min(W / w, H / h)` where `(W, H)` is `client` in physical pixels
/// and `(w, h)` is `region * render_k` in locked WebView2 physical pixels.
/// Inverse mouse hit-testing (`client_to_webview`) maps `(widget_x / s + x0, widget_y / s + y0)`.
pub fn compute_locked_visual(
    viewport: SourceViewport,
    region: CssRect,
    client: PhysSize,
    locked_k: f32,
) -> PortalGeometry {
    let viewport = bounded_viewport(viewport);
    let region = region.clamp_inside(&viewport);
    let vw = f64::from(viewport.width_css);
    let vh = f64::from(viewport.height_css);
    let size_cap = ((f64::from(MAX_PORTAL_SIDE) / vw.max(vh))
        .min((MAX_PORTAL_PIXELS as f64 / (vw * vh)).sqrt())) as f32;
    let base_k = finite_or(locked_k, 1.0).clamp(K_MIN, K_ABS_MAX.min(size_cap));
    let (render_k, bounds) = fit_pixel_budget(base_k, vw, vh);
    let offset_x = snap_offset(region.x, render_k);
    let offset_y = snap_offset(region.y, render_k);
    let src_w = (f64::from(region.w) * f64::from(render_k)).max(1.0);
    let src_h = (f64::from(region.h) * f64::from(render_k)).max(1.0);
    let sx = f64::from(client.w.max(1)) / src_w;
    let sy = f64::from(client.h.max(1)) / src_h;
    let visual_scale = sx.min(sy).clamp(0.05, 16.0) as f32;
    PortalGeometry {
        k: render_k * visual_scale,
        render_k,
        visual_scale,
        bounds,
        offset: PhysPoint {
            x: offset_x,
            y: offset_y,
        },
        clip: ScreenRect::new(0, 0, client.w, client.h),
        css_translate: CssPoint {
            x: -region.x,
            y: -region.y,
        },
        zoom_fallback: None,
        degrade: None,
    }
}

pub fn k_for_frame(region: &CssRect, frame_w: u32) -> f32 {
    let width = f64::from(finite_or(region.w, MIN_REGION).max(f32::MIN_POSITIVE));
    (f64::from(frame_w.max(1)) / width).min(f64::from(f32::MAX)) as f32
}

pub fn frame_for_k(region: &CssRect, k: f32) -> PhysSize {
    let k = f64::from(finite_or(k, 1.0).max(0.0));
    let side = |side| (f64::from(finite_or(side, 0.0)) * k).round().max(1.0) as u32;
    PhysSize::new(side(region.w), side(region.h))
}

pub fn reveal_resize(inp: &PortalInput, new_client: PhysSize, edge: ResizeEdge) -> CssRect {
    use ResizeEdge::*;

    let viewport = bounded_viewport(inp.viewport);
    let region = inp.region.clamp_inside(&viewport);
    let k = k_for_frame(&region, inp.client.w);
    let (x, w) = reveal_axis(
        region.x,
        region.w,
        new_client.w as f32 / k,
        viewport.width_css as f32,
        matches!(edge, Left | TopLeft | BottomLeft),
    );
    let (y, h) = reveal_axis(
        region.y,
        region.h,
        new_client.h as f32 / k,
        viewport.height_css as f32,
        matches!(edge, Top | TopLeft | TopRight),
    );
    CssRect { x, y, w, h }
}

pub fn client_to_webview(geometry: &PortalGeometry, point: PhysPoint) -> PhysPoint {
    let scale = f64::from(geometry.visual_scale);
    let map =
        |client: i32, offset: i32| ((f64::from(client) / scale).round() - f64::from(offset)) as i32;
    PhysPoint {
        x: map(point.x, geometry.offset.x),
        y: map(point.y, geometry.offset.y),
    }
}

pub fn webview_to_client(geometry: &PortalGeometry, point: PhysPoint) -> PhysPoint {
    let scale = f64::from(geometry.visual_scale);
    let map = |web: i32, offset: i32| ((f64::from(web) + f64::from(offset)) * scale).round() as i32;
    PhysPoint {
        x: map(point.x, geometry.offset.x),
        y: map(point.y, geometry.offset.y),
    }
}

fn bounded_viewport(mut viewport: SourceViewport) -> SourceViewport {
    viewport.width_css = viewport.width_css.clamp(MIN_REGION as u32, MAX_PORTAL_SIDE);
    viewport.height_css = viewport
        .height_css
        .clamp(MIN_REGION as u32, MAX_PORTAL_SIDE);
    viewport
}

fn reveal_axis(start: f32, old: f32, desired: f32, viewport: f32, reverse: bool) -> (f32, f32) {
    if reverse {
        let end = start + old;
        let size = desired.clamp(MIN_REGION, end.max(MIN_REGION));
        ((end - size).max(0.0), size)
    } else {
        (
            start,
            desired.clamp(MIN_REGION, (viewport - start).max(MIN_REGION)),
        )
    }
}

fn snap_offset(css: f32, render_k: f32) -> i32 {
    -(f64::from(css) * f64::from(render_k)).round() as i32
}

fn raster_bounds(k: f32, width: f64, height: f64) -> PhysSize {
    let k = f64::from(k);
    PhysSize::new((width * k).ceil() as u32, (height * k).ceil() as u32)
}

fn fits(bounds: PhysSize) -> bool {
    bounds.w.max(bounds.h) <= MAX_PORTAL_SIDE && bounds.area() <= MAX_PORTAL_PIXELS
}

fn fit_pixel_budget(k: f32, width: f64, height: f64) -> (f32, PhysSize) {
    let bounds = raster_bounds(k, width, height);
    if fits(bounds) {
        return (k, bounds);
    }

    // Ceil can take a raster at the theoretical cap past the integer pixel budget.
    let mut low = K_MIN;
    let mut high = k;
    for _ in 0..24 {
        let mid = (low + high) * 0.5;
        if fits(raster_bounds(mid, width, height)) {
            low = mid;
        } else {
            high = mid;
        }
    }
    (low, raster_bounds(low, width, height))
}
