use pinlet_core::{
    geometry::{MonitorId, PhysPoint, PhysSize, ScreenRect, VirtualDesktop},
    web::{
        placement::{estimate_placement, HeuristicInput, PlacementInput, ProbeResult},
        portal::{
            client_to_webview, compute, frame_for_k, k_for_frame, reveal_resize, webview_to_client,
            DegradeReason, PortalInput, K_MIN, MAX_PORTAL_PIXELS, MAX_PORTAL_SIDE,
        },
        protocol::BrowserWindowInfo,
        CssRect,
    },
    widget::{constrain_aspect, ResizeEdge},
};
use proptest::prelude::*;

use super::{desktop, region, viewport};

fn input() -> PortalInput {
    PortalInput {
        viewport: viewport(),
        region: region(),
        client: PhysSize::new(800, 450),
        strategy: Default::default(),
        live: false,
        committed_k: None,
    }
}

#[test]
fn p01_worked_example_keeps_the_layout_viewport() {
    let mut input = input();
    let result = compute(&input);
    assert_eq!(result.k, 1.25);
    assert_eq!(result.render_k, 1.25);
    assert_eq!(result.bounds, PhysSize::new(1920, 913));
    assert_eq!(result.offset, PhysPoint { x: -525, y: -120 });
    assert_eq!(result.clip, ScreenRect::new(0, 0, 800, 450));
    input.client = PhysSize::new(960, 540);
    let zoomed = compute(&input);
    assert_eq!(zoomed.bounds, PhysSize::new(2304, 1095));
    assert_eq!(zoomed.offset, PhysPoint { x: -630, y: -144 });
}

#[test]
fn p02_resize_at_constant_k_keeps_bounds_and_offset() {
    let mut input = input();
    let first = compute(&input);
    input.client.w = 900;
    input.region.w = 720.0;
    let second = compute(&input);
    assert_eq!(
        (first.k, first.bounds, first.offset),
        (second.k, second.bounds, second.offset)
    );
    assert_ne!(first.clip, second.clip);
}

proptest! {
    #[test]
    fn p03_ceil_preserves_locked_css_viewport(vw in 200u32..=16384, vh in 120u32..=16384, fw in 1u32..100_000) {
        let mut input = input();
        input.viewport.width_css = vw;
        input.viewport.height_css = vh;
        input.client.w = fw;
        let g = compute(&input);
        for (bounds, css) in [(g.bounds.w, vw), (g.bounds.h, vh)] {
            let px = f64::from(css) * f64::from(g.render_k);
            prop_assert!(f64::from(bounds) >= px && f64::from(bounds) < px + 1.0);
        }
        prop_assert!(g.bounds.area() <= MAX_PORTAL_PIXELS);
        prop_assert!(g.bounds.w.max(g.bounds.h) <= MAX_PORTAL_SIDE);
    }
}

#[test]
fn p04_offsets_snap_to_integer_pixels() {
    let mut input = input();
    input.region.x += 0.25;
    input.region.y += 0.75;
    let g = compute(&input);
    let x_error = (g.offset.x as f32 + input.region.x * g.render_k).abs();
    let y_error = (g.offset.y as f32 + input.region.y * g.render_k).abs();
    assert!(x_error <= 0.5 && y_error <= 0.5);
    assert_eq!(g, compute(&input));
}

#[test]
fn p05_live_resize_preserves_raster_bounds() {
    let mut input = input();
    let before = compute(&input);
    input.live = true;
    input.committed_k = Some(before.render_k);
    input.client = PhysSize::new(960, 540);
    let live = compute(&input);
    assert_eq!(
        (live.render_k, live.bounds, live.offset),
        (before.render_k, before.bounds, before.offset)
    );
    assert_eq!(live.visual_scale, 1.2);
    assert_eq!(live.clip.size(), input.client);
    assert_eq!(live.degrade, None);
}

#[test]
fn p06_large_viewport_degrades_within_pixel_budget() {
    let mut input = input();
    input.viewport.width_css = 3840;
    input.viewport.height_css = 2160;
    input.client.w = 2560;
    let g = compute(&input);
    assert_eq!(g.degrade, Some(DegradeReason::TooLarge));
    assert!(g.visual_scale > 1.0 && g.bounds.area() <= MAX_PORTAL_PIXELS);
}

#[test]
fn p07_minimum_raster_scale_supersamples_tiny_clients() {
    let mut input = input();
    input.client.w = 1;
    let g = compute(&input);
    assert_eq!(g.render_k, K_MIN);
    assert!(g.k > 0.0 && g.visual_scale < 1.0);
    assert_eq!(g.degrade, Some(DegradeReason::KClamped));
}

#[test]
fn p08_degenerate_inputs_get_finite_outputs() {
    let mut input = input();
    input.viewport.width_css = 0;
    input.viewport.height_css = u32::MAX;
    input.viewport.dpr = f32::NAN;
    input.region = CssRect {
        x: f32::NAN,
        y: f32::NEG_INFINITY,
        w: f32::INFINITY,
        h: 0.0,
    };
    input.client = PhysSize::default();
    input.live = true;
    for bad in [0.0, f32::NAN, f32::INFINITY] {
        input.committed_k = Some(bad);
        let g = compute(&input);
        assert!([
            g.k,
            g.render_k,
            g.visual_scale,
            g.css_translate.x,
            g.css_translate.y
        ]
        .into_iter()
        .all(f32::is_finite));
        assert!(!g.bounds.is_empty());
    }
}

#[test]
fn p09_reveal_keeps_the_opposite_edges_anchored() {
    let input = input();
    let r = reveal_resize(&input, PhysSize::new(925, 575), ResizeEdge::TopLeft);
    assert_eq!((r.x, r.y), (320.0, 0.0));
    assert_eq!(
        (r.right(), r.bottom()),
        (input.region.right(), input.region.bottom())
    );
}

#[test]
fn p10_reveal_changes_region_and_keeps_k() {
    let mut input = input();
    let client = PhysSize::new(925, 500);
    let before = k_for_frame(&input.region, input.client.w);
    let r = reveal_resize(&input, client, ResizeEdge::BottomRight);
    assert_eq!(frame_for_k(&r, before), client);
    input.region = r;
    input.client = client;
    assert_eq!(compute(&input).k, before);
}

#[test]
fn p11_client_to_webview_round_trips_signed_points() {
    let g = compute(&input());
    let client = PhysPoint { x: -7, y: 10 };
    let web = client_to_webview(&g, client);
    assert_eq!(web, PhysPoint { x: 518, y: 130 });
    assert_eq!(webview_to_client(&g, web), client);
    assert_eq!(
        client_to_webview(&g, PhysPoint::default()),
        PhysPoint { x: 525, y: 120 }
    );
}

#[test]
fn p12_zoom_fallback_uses_host_monitor_scale() {
    let g = compute(&input());
    assert_eq!(g.zoom_fallback, None);
    assert_eq!(g.with_zoom_fallback(1.5).zoom_fallback, Some(1.25 / 1.5));
    assert_eq!(g.with_zoom_fallback(0.01).zoom_fallback, Some(5.0));
    assert_eq!(g.with_zoom_fallback(0.0).zoom_fallback, None);
}

#[test]
fn p13_clamps_negative_origin_and_huge_region() {
    let mut input = input();
    input.region = CssRect {
        x: -200.0,
        y: 100_000.0,
        w: 1e20,
        h: 1e20,
    };
    let r = input.region.clamp_inside(&input.viewport);
    assert_eq!(
        r,
        CssRect {
            x: 0.0,
            y: 0.0,
            w: 1536.0,
            h: 730.0
        }
    );
    assert_eq!(compute(&input).offset, PhysPoint::default());
}

#[test]
fn p14_region_aspect_flows_into_v1_constraint() {
    let input = input();
    let frame = constrain_aspect(
        ScreenRect::new(10, 20, 960, 450),
        ResizeEdge::Right,
        input.region.w / input.region.h,
    );
    assert_eq!(frame.size(), PhysSize::new(960, 540));
}

fn heuristic() -> HeuristicInput {
    HeuristicInput {
        window: BrowserWindowInfo {
            left: 120,
            top: 40,
            width: 1552,
            height: 850,
            maximized: false,
        },
        viewport: viewport(),
        zoom: 1.0,
    }
}

#[test]
fn pl01_native_probe_places_exactly_with_measured_width() {
    let p = estimate_placement(
        PlacementInput::Probe {
            viewport: ProbeResult {
                origin: PhysPoint { x: 160, y: 190 },
                size: PhysSize::new(1920, 913),
            },
            inner_w: 1536,
        },
        region(),
        &desktop(),
    );
    assert_eq!(p.frame, ScreenRect::new(685, 310, 800, 450));
    assert_eq!(p.k0, 1.25);
}

#[test]
fn pl02_heuristic_uses_dpr_for_125_percent() {
    let p = estimate_placement(PlacementInput::Heuristic(heuristic()), region(), &desktop());
    assert_eq!(p.frame, ScreenRect::new(685, 310, 800, 450));
    assert_eq!(p.k0, 1.25);
}

#[test]
fn pl03_heuristic_separates_browser_zoom_from_os_scaling() {
    let mut input = heuristic();
    input.zoom = 1.5;
    input.viewport.dpr = 1.875;
    input.window.height = 1200;
    let p = estimate_placement(PlacementInput::Heuristic(input), region(), &desktop());
    assert_eq!(p.frame, ScreenRect::new(948, 351, 1200, 675));
    assert_eq!(p.k0, 1.875);
}

#[test]
fn pl04_probe_supports_negative_monitor_origins() {
    let p = estimate_placement(
        PlacementInput::Probe {
            viewport: ProbeResult {
                origin: PhysPoint { x: -2560, y: -320 },
                size: PhysSize::new(1920, 913),
            },
            inner_w: 1536,
        },
        region(),
        &desktop(),
    );
    assert_eq!(p.frame, ScreenRect::new(-2035, -200, 800, 450));
    assert_eq!(p.monitor, Some(MonitorId(2)));
}

#[test]
fn pl05_heuristic_maps_mixed_dpi_to_the_physical_monitor() {
    let mut input = heuristic();
    input.window.left = -1600;
    input.window.top = -200;
    input.viewport.dpr = 1.5;
    let p = estimate_placement(PlacementInput::Heuristic(input), region(), &desktop());
    assert_eq!(p.frame, ScreenRect::new(-1758, 12, 960, 540));
    assert_eq!(p.monitor, Some(MonitorId(2)));
}

#[test]
fn pl06_offscreen_placement_is_clamped() {
    let desktop = desktop();
    let p = estimate_placement(
        PlacementInput::Probe {
            viewport: ProbeResult {
                origin: PhysPoint { x: 5000, y: 5000 },
                size: PhysSize::new(1920, 913),
            },
            inner_w: 1536,
        },
        region(),
        &desktop,
    );
    assert_eq!(p.frame, ScreenRect::new(1760, 1150, 800, 450));
    assert_eq!(p.monitor, Some(MonitorId(1)));
}

#[test]
fn pl07_maximized_windows_skip_the_border() {
    let mut input = heuristic();
    input.window.maximized = true;
    let p = estimate_placement(PlacementInput::Heuristic(input), region(), &desktop());
    assert_eq!(p.frame, ScreenRect::new(675, 320, 800, 450));
}

#[test]
fn pl08_degenerate_placement_is_defined_on_an_empty_desktop() {
    let p = estimate_placement(
        PlacementInput::Probe {
            viewport: ProbeResult {
                origin: PhysPoint::default(),
                size: PhysSize::default(),
            },
            inner_w: 0,
        },
        CssRect {
            x: f32::NAN,
            y: -100.0,
            w: 0.0,
            h: f32::INFINITY,
        },
        &VirtualDesktop::default(),
    );
    assert_eq!(p.frame, ScreenRect::new(0, 0, 1, 1));
    assert_eq!(p.k0, 1.0);
    assert_eq!(p.monitor, None);
}
