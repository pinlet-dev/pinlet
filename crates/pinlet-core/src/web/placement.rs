use crate::geometry::{MonitorId, PhysPoint, PhysSize, ScreenRect, VirtualDesktop};

use super::{
    clip::finite_or, portal::frame_for_k, protocol::BrowserWindowInfo, CssRect, SourceViewport,
};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ProbeResult {
    pub origin: PhysPoint,
    pub size: PhysSize,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct HeuristicInput {
    pub window: BrowserWindowInfo,
    pub viewport: SourceViewport,
    pub zoom: f32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum PlacementInput {
    Probe { viewport: ProbeResult, inner_w: u32 },
    Heuristic(HeuristicInput),
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Placement {
    pub frame: ScreenRect,
    pub k0: f32,
    pub monitor: Option<MonitorId>,
}

pub fn estimate_placement(
    input: PlacementInput,
    region: CssRect,
    desktop: &VirtualDesktop,
) -> Placement {
    let (origin, k0) = match input {
        PlacementInput::Probe { viewport, inner_w } => {
            let k0 = viewport.size.w.max(1) as f32 / inner_w.max(1) as f32;
            (viewport.origin, k0)
        }
        PlacementInput::Heuristic(input) => heuristic_origin(input),
    };
    let size = frame_for_k(&region, k0);
    let offset = |p| (finite_or(p, 0.0).max(0.0) * k0).round() as i32;
    let frame = desktop.clamp_rect_visible(&ScreenRect::new(
        origin.x.saturating_add(offset(region.x)),
        origin.y.saturating_add(offset(region.y)),
        size.w,
        size.h,
    ));
    Placement {
        frame,
        k0,
        monitor: desktop.monitor_for_rect(&frame).map(|info| info.id),
    }
}

fn heuristic_origin(input: HeuristicInput) -> (PhysPoint, f32) {
    let dpr = f64::from(finite_or(input.viewport.dpr, 1.0).clamp(0.5, 8.0));
    let zoom = f64::from(finite_or(input.zoom, 1.0).clamp(0.25, 5.0));
    let scale = dpr / zoom;
    let window = input.window;
    let border = if window.maximized { 0.0 } else { 8.0 * scale };
    let chrome_height =
        (f64::from(window.height) * scale - f64::from(input.viewport.height_css) * dpr - border)
            .max(0.0);
    let origin = PhysPoint {
        x: (f64::from(window.left) * scale + border).round() as i32,
        y: (f64::from(window.top) * scale + chrome_height).round() as i32,
    };
    (origin, dpr as f32)
}
