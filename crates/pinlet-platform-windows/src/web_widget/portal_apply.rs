use pinlet_core::{
    geometry::{PhysPoint, PhysSize},
    web::{input_mode::WebInputMode, portal::PortalGeometry, SourceViewport},
};
use pinlet_platform::web::GeometryCommit;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller3, COREWEBVIEW2_BOUNDS_MODE,
    COREWEBVIEW2_BOUNDS_MODE_USE_RASTERIZATION_SCALE,
};
use windows::{core::Result, Win32::Foundation::RECT};

use super::composition::WebComposition;

#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum ApplyStep {
    RasterScale(f32),
    Bounds(PhysSize),
    Offset(PhysPoint),
    Transform(f32),
    Clip(PhysSize),
    Commit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ControllerLayout {
    pub mode: COREWEBVIEW2_BOUNDS_MODE,
    pub raster: f32,
    pub bounds: RECT,
    pub zoom: f64,
}

/// Locks WebView2 logical viewport dimensions (`viewport.width_css × viewport.height_css`)
/// and `ZoomFactor` (`1.0`) permanently so corner resizing never triggers responsive reflow.
///
/// Visual scaling is performed exclusively via DirectComposition `SetTransform(s)` + `SetClip`.
/// In Interactive mode, the controller origin is shifted by `geometry.offset` so Chromium's
/// native IME candidate window follows the caret without changing viewport size or zoom.
pub(super) fn controller_layout(
    viewport: SourceViewport,
    geometry: &PortalGeometry,
    mode: WebInputMode,
    _monitor_scale: f32,
) -> ControllerLayout {
    let origin = if mode == WebInputMode::Interactive {
        geometry.offset
    } else {
        PhysPoint::default()
    };
    let k = geometry.render_k;
    ControllerLayout {
        mode: COREWEBVIEW2_BOUNDS_MODE_USE_RASTERIZATION_SCALE,
        raster: k,
        bounds: logical_bounds(viewport, origin, k),
        zoom: 1.0,
    }
}

pub(super) fn plan_apply(
    geometry: &PortalGeometry,
    commit: GeometryCommit,
) -> impl Iterator<Item = ApplyStep> {
    let chromium = (commit == GeometryCommit::Final).then_some([
        ApplyStep::RasterScale(geometry.render_k),
        ApplyStep::Bounds(geometry.bounds),
    ]);
    chromium.into_iter().flatten().chain([
        ApplyStep::Offset(geometry.offset),
        ApplyStep::Transform(geometry.visual_scale),
        ApplyStep::Clip(geometry.clip.size()),
        ApplyStep::Commit,
    ])
}

pub(super) fn apply(
    composition: &WebComposition,
    controller: Option<&ICoreWebView2Controller3>,
    geometry: &PortalGeometry,
    layout: Option<ControllerLayout>,
    commit: GeometryCommit,
    corner_radius: f32,
) -> Result<()> {
    for step in plan_apply(geometry, commit) {
        match step {
            ApplyStep::RasterScale(_) => {
                if let (Some(controller), Some(layout)) = (controller, layout) {
                    // SAFETY: The live STA controller receives a valid mode and scale.
                    unsafe {
                        controller.SetBoundsMode(layout.mode)?;
                        controller.SetRasterizationScale(f64::from(layout.raster))?;
                    }
                }
            }
            ApplyStep::Bounds(_) => {
                if let (Some(controller), Some(layout)) = (controller, layout) {
                    // SAFETY: The portal validation bounds the viewport and locks zoom at 1.0.
                    unsafe { controller.SetBoundsAndZoomFactor(layout.bounds, layout.zoom) }?;
                }
            }
            ApplyStep::Offset(offset) => composition.offset(offset)?,
            ApplyStep::Transform(scale) => composition.scale(scale)?,
            ApplyStep::Clip(size) => composition.clip(size, corner_radius)?,
            ApplyStep::Commit => composition.commit()?,
        }
    }
    Ok(())
}

pub(super) fn logical_bounds(
    viewport: SourceViewport,
    visual_origin: PhysPoint,
    render_k: f32,
) -> RECT {
    let x = (visual_origin.x as f32 / render_k).round() as i32;
    let y = (visual_origin.y as f32 / render_k).round() as i32;
    RECT {
        left: x,
        top: y,
        right: x.saturating_add(viewport.width_css as i32),
        bottom: y.saturating_add(viewport.height_css as i32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pinlet_core::{
        geometry::ScreenRect,
        web::{portal::compute_locked_visual, CssRect},
    };

    #[test]
    fn locked_viewport_keeps_zoom_at_one_and_preserves_css_dimensions_across_resize() {
        let viewport = SourceViewport {
            width_css: 1200,
            height_css: 800,
            dpr: 1.0,
            scrollbar_w_css: 0,
        };
        let region = CssRect {
            x: 8.0,
            y: 300.0,
            w: 632.0,
            h: 220.0,
        };
        let initial = compute_locked_visual(
            viewport,
            region,
            ScreenRect::new(0, 0, 632, 220).size(),
            1.0,
        );
        let resized = compute_locked_visual(
            viewport,
            region,
            ScreenRect::new(0, 0, 316, 110).size(),
            1.0,
        );
        let pin_initial = controller_layout(viewport, &initial, WebInputMode::Pin, 1.5);
        let pin_resized = controller_layout(viewport, &resized, WebInputMode::Pin, 1.5);
        assert_eq!(pin_initial, pin_resized);
        assert_eq!(pin_initial.zoom, 1.0);
        assert_eq!(pin_initial.bounds.right - pin_initial.bounds.left, 1200);
        assert_eq!(pin_initial.bounds.bottom - pin_initial.bounds.top, 800);
        assert!((resized.visual_scale - 0.5).abs() < 1e-4);

        let interactive = controller_layout(viewport, &initial, WebInputMode::Interactive, 1.5);
        assert_eq!(interactive.zoom, 1.0);
        assert_eq!(interactive.bounds.right - interactive.bounds.left, 1200);
        assert_eq!(interactive.bounds.bottom - interactive.bounds.top, 800);
        assert_eq!(
            (interactive.bounds.left, interactive.bounds.top),
            (-8, -300)
        );
    }
}
