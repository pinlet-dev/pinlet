use pinlet_core::{
    geometry::{PhysSize, ScreenRect},
    web::{
        portal_css::build_injection, ClipError, ClipOrigin, ClipStrategy, CookiePolicy, CssPoint,
        ScrollbarPolicy, UrlError, UserAgentKind, WebClipSpec, WebUrl,
    },
    widget::{RefreshRate, WidgetDefaults, WidgetId, WidgetState},
};
use serde_json::json;

use super::spec;

#[test]
fn u01_accepts_http_and_https() {
    assert!(!WebUrl::parse("http://a.b").unwrap().is_secure());
    assert!(WebUrl::parse("HTTPS://a.b").unwrap().is_secure());
}

#[test]
fn u02_rejects_disallowed_schemes() {
    for url in [
        "javascript:alert(1)",
        "file:///path",
        "data:text/html,hi",
        "ftp://a.b",
    ] {
        assert_eq!(WebUrl::parse(url), Err(UrlError::Scheme));
    }
}

#[test]
fn u03_rejects_controls_and_backslashes() {
    for url in [
        "https://a.b/\x00",
        "https://a.b\t",
        "https://a.b\\c",
        "https://a.b/\x7f",
    ] {
        assert_eq!(WebUrl::parse(url), Err(UrlError::Control));
    }
}

#[test]
fn u04_caps_input_bytes() {
    let root = "https://a.b/";
    assert!(WebUrl::parse(&format!("{root}{}", "x".repeat(2048 - root.len()))).is_ok());
    assert_eq!(
        WebUrl::parse(&format!("{root}{}", "x".repeat(2049 - root.len()))),
        Err(UrlError::TooLong)
    );
}

#[test]
fn u05_rejects_missing_and_malformed_hosts() {
    for url in [
        "https://",
        "https:///a.b",
        "https://user@:80/x",
        "https://a..b",
        "https://a.b:65536",
    ] {
        assert_eq!(WebUrl::parse(url), Err(UrlError::Host));
    }
}

#[test]
fn u06_host_omits_userinfo_and_port() {
    let url = WebUrl::parse("https://user:pass@UPPER.Example:8443/private?key=token").unwrap();
    assert_eq!(url.host(), "upper.example");
    assert_eq!(
        url.as_str(),
        "https://user:pass@upper.example:8443/private?key=token"
    );
    let debug = format!("{url:?}");
    for secret in ["pass", "private", "token"] {
        assert!(!debug.contains(secret));
    }
}

#[test]
fn u07_clipboard_strips_wrapping_and_punctuation() {
    assert_eq!(
        WebUrl::from_clipboard_text("  <https://a.b/c>.\n")
            .unwrap()
            .as_str(),
        "https://a.b/c"
    );
}

#[test]
fn u08_clipboard_upgrades_bare_hostname() {
    assert_eq!(
        WebUrl::from_clipboard_text("a.b/c").unwrap().as_str(),
        "https://a.b/c"
    );
}

#[test]
fn u09_clipboard_only_uses_first_token() {
    assert_eq!(
        WebUrl::from_clipboard_text("http://a.b\nhttps://c.d")
            .unwrap()
            .host(),
        "a.b"
    );
    assert!(WebUrl::from_clipboard_text("See https://a.b").is_none());
}

#[test]
fn u10_clipboard_plain_words_and_mail_are_ignored() {
    for text in ["look here", "word", "name@example.test", ""] {
        assert_eq!(WebUrl::from_clipboard_text(text), None);
    }
}

#[test]
fn u11_unicode_idn_host() {
    let url = WebUrl::parse("https://BÜCHER.example/bibliothek").unwrap();
    assert_eq!(url.host(), "bücher.example");
}

#[test]
fn u12_punycode_idn_host() {
    let url = WebUrl::parse("https://XN--BCHER-KVA.example/").unwrap();
    assert_eq!(url.host(), "xn--bcher-kva.example");
}

#[test]
fn u13_ipv6_literal_is_recognized() {
    let url = WebUrl::parse("https://[2001:DB8::1]/x").unwrap();
    assert_eq!(url.host(), "2001:db8::1");
    assert_eq!(
        WebUrl::parse("https://[2001:db8::badz]/x"),
        Err(UrlError::Host)
    );
}

#[test]
fn u14_ipv6_loopback_allows_a_port() {
    assert_eq!(WebUrl::parse("http://[::1]:8080").unwrap().host(), "::1");
    assert_eq!(
        WebUrl::from_clipboard_text("[::1]:8080").unwrap().as_str(),
        "https://[::1]:8080"
    );
}

#[test]
fn u15_localhost_is_a_valid_host() {
    assert_eq!(
        WebUrl::parse("http://LOCALHOST:8080/").unwrap().host(),
        "localhost"
    );
}

#[test]
fn u16_clipboard_accepts_bare_localhost_with_a_port() {
    assert_eq!(
        WebUrl::from_clipboard_text("localhost:8080/home")
            .unwrap()
            .as_str(),
        "https://localhost:8080/home"
    );
}

#[test]
fn cl01_clamps_the_visible_region() {
    let mut clip = spec();
    clip.region.x = 1500.0;
    clip.region.y = 700.0;
    let region = clip.validated().unwrap().region;
    assert_eq!(
        (region.x, region.y, region.w, region.h),
        (1500.0, 700.0, 36.0, 30.0)
    );
}

#[test]
fn cl02_minimum_region_is_eight_css_pixels() {
    let mut clip = spec();
    clip.region.w = 8.0;
    clip.region.h = 8.0;
    assert!(clip.clone().validated().is_ok());
    clip.region.x = 1530.0;
    assert_eq!(clip.validated(), Err(ClipError::RegionTooSmall));
}

#[test]
fn cl03_nonfinite_and_negative_values_are_rejected() {
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
        let mut clip = spec();
        clip.scroll.y = value;
        assert_eq!(clip.validated(), Err(ClipError::Coordinates));
        let mut clip = spec();
        clip.region.y = value;
        assert_eq!(clip.validated(), Err(ClipError::Coordinates));
    }
}

#[test]
fn cl04_repairs_finite_dpr_and_scrollbar_width() {
    let mut clip = spec();
    clip.viewport.dpr = 0.01;
    clip.viewport.scrollbar_w_css = 300;
    let vp = clip.clone().validated().unwrap().viewport;
    assert_eq!((vp.dpr, vp.scrollbar_w_css), (0.5, 40));
    clip.viewport.dpr = 10.0;
    assert_eq!(clip.validated().unwrap().viewport.dpr, 8.0);
}

#[test]
fn cl05_clamps_reload_interval() {
    for (before, after) in [
        (None, None),
        (Some(0), Some(5)),
        (Some(u32::MAX), Some(86_400)),
    ] {
        let mut clip = spec();
        clip.reload_every_s = before;
        assert_eq!(clip.validated().unwrap().reload_every_s, after);
    }
}

#[test]
fn cl06_limits_selector_count_and_length() {
    let mut clip = spec();
    clip.hide_selectors = vec!["x".repeat(200); 16];
    assert!(clip.clone().validated().is_ok());
    clip.hide_selectors.push("div".into());
    assert_eq!(clip.clone().validated(), Err(ClipError::Selectors));
    clip.hide_selectors.pop();
    clip.hide_selectors[0].push('x');
    assert_eq!(clip.validated(), Err(ClipError::Selectors));
}

#[test]
fn cl07_unknown_enum_values_repair_and_cookie_policy_fails_closed() {
    let mut data = serde_json::to_value(spec()).unwrap();
    for field in [
        "strategy",
        "scrollbar",
        "cookie_policy",
        "origin",
        "user_agent",
    ] {
        data[field] = json!("future");
    }
    let clip = serde_json::from_value::<WebClipSpec>(data)
        .unwrap()
        .validated()
        .unwrap();
    assert_eq!(clip.strategy, ClipStrategy::VisualOffset);
    assert_eq!(clip.scrollbar, ScrollbarPolicy::TransparentGutter);
    assert_eq!(clip.origin, ClipOrigin::Debug);
    assert_eq!(clip.cookie_policy, CookiePolicy::Off);
    assert_eq!(clip.user_agent, UserAgentKind::Desktop);
}

#[test]
fn cl08_serde_round_trip_preserves_spec() {
    let mut clip = spec();
    clip.scroll = CssPoint { x: 20.0, y: 300.0 };
    clip.reload_every_s = Some(720);
    clip.hide_selectors = vec![".notice".into()];
    assert_eq!(
        serde_json::from_slice::<WebClipSpec>(&serde_json::to_vec(&clip).unwrap()).unwrap(),
        clip
    );
}

#[test]
fn cl09_missing_optional_fields_get_safe_defaults() {
    let clip: WebClipSpec = serde_json::from_value(json!({
        "url": "http://a.b",
        "viewport": { "width_css": 800, "height_css": 600, "dpr": 1 },
        "region": { "x": 0, "y": 0, "w": 30, "h": 20 }
    }))
    .unwrap();
    assert_eq!(clip.scroll, CssPoint::default());
    assert_eq!(clip.viewport.scrollbar_w_css, 0);
    assert!(clip.muted && clip.hide_selectors.is_empty());
    assert_eq!(clip.cookie_policy, CookiePolicy::NonHttpOnly);
    assert_eq!(clip.reload_every_s, None);
}

#[test]
fn cl10_widget_scale_tracks_physical_pixels_per_css_pixel() {
    let clip = spec();
    let frame = ScreenRect::new(-42, -18, 800, 450);
    let mut widget = WidgetState::from_web_clip(
        WidgetId(7),
        clip.clone(),
        frame,
        1.25,
        &WidgetDefaults {
            lock_aspect: false,
            always_on_top: false,
            ..Default::default()
        },
        123,
    );
    assert_eq!(widget.frame, frame);
    assert_eq!(widget.source_size, PhysSize::new(800, 450));
    assert_eq!(widget.web_clip(), Some(&clip));
    assert_eq!(widget.refresh, RefreshRate::Manual);
    assert!(widget.lock_aspect && !widget.always_on_top);
    widget.frame.w = 960;
    widget.recompute_scale();
    assert_eq!(widget.web_scale_k(), Some(1.5));
    assert_eq!(widget.scale, 1.5 / 1.25);
}

fn css(script: &str) -> String {
    let (_, tail) = script.split_once("const css=").unwrap();
    let (literal, _) = tail.split_once(";const install").unwrap();
    serde_json::from_str(literal).unwrap()
}

#[test]
fn css01_transparent_gutter_golden() {
    let script = build_injection(&spec(), CssPoint::default());
    assert_eq!(css(&script), concat!(
        "html{overscroll-behavior:none !important}",
        "html::-webkit-scrollbar,body::-webkit-scrollbar,*::-webkit-scrollbar{width:15px;height:15px;background:transparent}",
        "*::-webkit-scrollbar-thumb,*::-webkit-scrollbar-track,*::-webkit-scrollbar-corner{background:transparent;border:0}",
        "*::-webkit-scrollbar-button{display:none}"
    ));
    assert!(script.starts_with("(()=>{if(window!==window.top)return;"));
    assert!(script.contains("st.textContent=css"));
}

#[test]
fn css02_overlay_scrollbar_leaves_no_gutter_rule() {
    let mut clip = spec();
    clip.viewport.scrollbar_w_css = 0;
    assert_eq!(
        css(&build_injection(&clip, CssPoint::default())),
        "html{overscroll-behavior:none !important}"
    );
}

#[test]
fn css03_hide_golden() {
    let mut clip = spec();
    clip.scrollbar = ScrollbarPolicy::Hide;
    assert_eq!(
        css(&build_injection(&clip, CssPoint::default())),
        concat!(
        "html{overscroll-behavior:none !important}",
        "html,body,*{scrollbar-width:none!important}*::-webkit-scrollbar{display:none!important}"
    )
    );
}

#[test]
fn css04_rejects_selector_rule_and_script_delimiters() {
    for selector in [
        "body{color:red",
        "body}",
        "</style",
        "@import 'x';div",
        "x/*",
    ] {
        let mut clip = spec();
        clip.hide_selectors.push(selector.into());
        assert_eq!(clip.clone().validated(), Err(ClipError::Selectors));
        assert!(!build_injection(&clip, CssPoint::default()).contains(selector));
    }
}

#[test]
fn css05_transform_uses_geometry_translation_and_locked_dimensions() {
    let mut clip = spec();
    let translate = CssPoint {
        x: -420.0,
        y: -96.0,
    };
    assert!(!css(&build_injection(&clip, translate)).contains("transform:"));
    clip.strategy = ClipStrategy::CssTransform;
    assert!(css(&build_injection(&clip, translate)).contains(concat!(
        "html{transform:translate(-420px,-96px)!important;transform-origin:0 0!important;",
        "width:1536px!important;height:730px!important;overflow:hidden!important}"
    )));
}

#[test]
fn css06_scroll_restore_runs_only_for_nonzero_position() {
    let mut clip = spec();
    assert!(!build_injection(&clip, CssPoint::default()).contains("scrollTo"));
    clip.scroll.y = 240.0;
    let script = build_injection(&clip, CssPoint::default());
    for expected in [
        "sy=240",
        "DOMContentLoaded",
        "requestAnimationFrame",
        "performance.now()+3000",
        "pointerdown",
        "scrollTo",
    ] {
        assert!(script.contains(expected), "{expected}");
    }
}

#[test]
fn css07_transparent_policy_preserves_native_gutter_width() {
    assert!(!build_injection(&spec(), CssPoint::default()).contains("scrollbar-width"));
}

#[test]
fn css08_unicode_quotes_and_backslashes_are_js_escaped() {
    let mut clip = spec();
    let selector = r#"[data-label="中文 \26 😀 <text>"]"#;
    clip.hide_selectors = vec![selector.into()];
    let script = build_injection(&clip, CssPoint::default());
    assert!(script.is_ascii());
    assert!(script.contains(r"\u4e2d\u6587 \\26 \ud83d\ude00 \u003ctext>"));
    assert!(css(&script).contains(&format!("{selector}{{display:none!important}}")));
}
