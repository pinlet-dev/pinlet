use pinlet_core::{
    geometry::{MonitorId, MonitorInfo, ScreenRect, VirtualDesktop},
    web::{CssPoint, CssRect, SourceViewport, WebClipSpec},
};
use serde_json::{json, Value};

#[path = "web_m9/cookies.rs"]
mod cookies;
#[path = "web_m9/model.rs"]
mod model;
#[path = "web_m9/persist_config.rs"]
mod persist_config;
#[path = "web_m9/picker.rs"]
mod picker;
#[path = "web_m9/portal.rs"]
mod portal;
#[path = "web_m9/reducer.rs"]
mod reducer;
#[path = "web_m9/wire.rs"]
mod wire;

fn viewport() -> SourceViewport {
    SourceViewport {
        width_css: 1536,
        height_css: 730,
        dpr: 1.25,
        scrollbar_w_css: 15,
    }
}

fn region() -> CssRect {
    CssRect {
        x: 420.0,
        y: 96.0,
        w: 640.0,
        h: 360.0,
    }
}

fn spec() -> WebClipSpec {
    serde_json::from_value(json!({
        "url": "https://example.test/dashboard?view=compact",
        "viewport": viewport(),
        "region": region(),
        "scroll": CssPoint::default(),
        "title_hint": "Dashboard"
    }))
    .unwrap()
}

fn monitor(id: u64, bounds: ScreenRect, dpi: u32) -> MonitorInfo {
    MonitorInfo {
        id: MonitorId(id),
        name: format!("Display {id}"),
        bounds,
        work_area: bounds,
        dpi,
        scale: dpi as f32 / 96.0,
        is_primary: id == 1,
        refresh_hz: 60.0,
    }
}

fn desktop() -> VirtualDesktop {
    VirtualDesktop {
        monitors: vec![
            monitor(1, ScreenRect::new(0, 0, 2560, 1600), 120),
            monitor(2, ScreenRect::new(-2560, -400, 2560, 1600), 144),
        ],
    }
}

fn clip_request() -> Value {
    json!({
        "type": "clip.create",
        "v": 1,
        "req_id": "request-42",
        "browser": "chrome",
        "ext_version": "2.0.0",
        "page": {
            "url": "https://example.test/dashboard?view=compact", "title": "Dashboard",
            "inner_w": 1536, "inner_h": 730, "client_w": 1521, "dpr": 1.25, "zoom": 1,
            "scroll_x": 0, "scroll_y": 240
        },
        "region": region(),
        "window": { "left": 120, "top": 40, "width": 1552, "height": 850 }
    })
}
