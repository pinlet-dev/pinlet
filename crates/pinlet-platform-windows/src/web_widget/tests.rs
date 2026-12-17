use std::{cell::RefCell, collections::HashSet, fs, path::Path, rc::Rc};

use pinlet_core::{
    config::WebConfig,
    geometry::{PhysPoint, PhysSize, ScreenRect},
    web::{portal, ClipStrategy, CssRect, SourceViewport},
};
use pinlet_platform::{
    web::{ClearScope, GeometryCommit},
    PlatformPaths,
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PERMISSION_KIND_CAMERA, COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ,
    COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
    COREWEBVIEW2_PERMISSION_STATE_DENY,
};

use super::{
    env_options::build_env_spec,
    host_events::TokenBag,
    host_nav::{navigation_allowed, permission_state, popup_url, WAKE_AUDIO_SCRIPT},
    portal_apply::{plan_apply, ApplyStep},
    profile::{self, ClearPlan},
    session_cookies::select_promotable,
};

pub(super) fn paths(profile: &str) -> PlatformPaths {
    PlatformPaths {
        config_dir: "data".into(),
        cache_dir: "data/cache".into(),
        log_dir: "data/logs".into(),
        default_save_dir: "data/saves".into(),
        default_recording_dir: "data/videos".into(),
        exe_path: "pinlet.exe".into(),
        web_profile_dir: profile.into(),
        native_host_dir: "data/nm".into(),
    }
}

fn saved() -> HashSet<String> {
    ["app.example.test", "127.0.0.1"].map(str::to_owned).into()
}

#[test]
#[ignore = "checks native Web widget and picker composition windows on Windows"]
fn native_capture_affinity_for_web_widget_and_picker() -> windows::core::Result<()> {
    use std::sync::Arc;

    use pinlet_core::{
        controller::AppEvent,
        web::WebClipSpec,
        widget::{WidgetId, WidgetState},
    };
    use pinlet_platform::{web::WebPickRequest, EventSink};
    use windows::Win32::UI::WindowsAndMessaging::{WDA_EXCLUDEFROMCAPTURE, WDA_NONE};

    use super::{web_picker_window::PickerWindow, window::WebWidgetWindow};
    use crate::{
        gfx::GfxDevice,
        runtime::dpi::enable_per_monitor_v2,
        system::capture_affinity::{read_affinity, set_excluded},
    };

    struct IgnoreEvents;
    impl EventSink for IgnoreEvents {
        fn send(&self, _: AppEvent) {}
    }

    enable_per_monitor_v2()?;
    let gfx = GfxDevice::acquire()?;
    let mut monitor = crate::ui_host::window::cursor_monitor()?;
    let corner = monitor.work_area;
    monitor.work_area = ScreenRect::new(corner.x, corner.y, 360, 240);
    let clip: WebClipSpec = serde_json::from_value(serde_json::json!({
        "url": "https://example.test/",
        "viewport": { "width_css": 360, "height_css": 240, "dpr": 1.0 },
        "region": { "x": 0, "y": 0, "w": 120, "h": 80 }
    }))
    .unwrap();
    let request = WebPickRequest {
        url: Some(clip.url.clone()),
        monitor,
        accent: [76, 141, 255],
        web: WebConfig::default(),
        launcher_style: pinlet_core::config::WidgetLauncherStyle::default(),
        dark_mode: true,
        is_muted: false,
        always_on_top: true,
    };
    let open_window_pair = || {
        let frame = ScreenRect::new(corner.x, corner.y, 120, 80);
        let state = WidgetState::from_web_clip(
            WidgetId(1),
            clip.clone(),
            frame,
            1.0,
            &Default::default(),
            0,
        );
        let widget = WebWidgetWindow::create(state, Arc::clone(&gfx), Arc::new(IgnoreEvents))?;
        widget.show(true)?;
        let picker = PickerWindow::create(&request, Arc::clone(&gfx), Arc::new(IgnoreEvents))?;
        Ok::<_, windows::core::Error>((widget, picker))
    };

    let (widget, picker) = open_window_pair()?;
    for hwnd in [widget.handle()?, picker.handle()?] {
        assert_eq!(read_affinity(hwnd)?, WDA_EXCLUDEFROMCAPTURE.0);
    }
    set_excluded(false)?;
    let (new_widget, new_picker) = open_window_pair()?;
    let windows = [
        widget.handle()?,
        picker.handle()?,
        new_widget.handle()?,
        new_picker.handle()?,
    ];
    for hwnd in windows {
        assert_eq!(read_affinity(hwnd)?, WDA_NONE.0);
    }
    set_excluded(true)?;
    for hwnd in windows {
        assert_eq!(read_affinity(hwnd)?, WDA_EXCLUDEFROMCAPTURE.0);
    }
    Ok(())
}

#[test]
fn sc01_only_session_cookies_are_candidates() {
    assert!(select_promotable(true, "app.example.test", &saved(), 100.0, 14).is_some());
    assert!(select_promotable(false, "app.example.test", &saved(), 100.0, 14).is_none());
}

#[test]
fn sc02_host_only_cookie_needs_an_exact_saved_host() {
    assert!(select_promotable(true, "example.test", &saved(), 100.0, 14).is_none());
    assert!(select_promotable(true, "APP.EXAMPLE.TEST", &saved(), 100.0, 14).is_some());
}

#[test]
fn sc03_domain_cookie_matches_at_a_label_boundary() {
    assert!(select_promotable(true, ".example.test", &saved(), 100.0, 14).is_some());
    assert!(select_promotable(true, ".ample.test", &saved(), 100.0, 14).is_none());
}

#[test]
fn sc04_expiry_uses_unix_seconds_and_configured_ttl() {
    assert_eq!(
        select_promotable(true, "app.example.test", &saved(), 100.25, 14),
        Some(1_209_700.25)
    );
    assert_eq!(
        select_promotable(true, "app.example.test", &saved(), 100.25, 1),
        Some(86_500.25)
    );
}

#[test]
fn sc05_ttl_zero_disables_promotion() {
    assert!(select_promotable(true, "app.example.test", &saved(), 100.0, 0).is_none());
}

#[test]
fn sc06_third_party_and_public_suffix_are_excluded() {
    assert!(select_promotable(true, "metrics.example.test", &saved(), 100.0, 14).is_none());
    assert!(select_promotable(true, ".test", &saved(), 100.0, 14).is_none());
}

#[test]
fn sc07_loopback_host_matches_itself() {
    assert!(select_promotable(true, "127.0.0.1", &saved(), 100.0, 14).is_some());
    assert!(select_promotable(true, "localhost", &saved(), 100.0, 14).is_none());
}

#[test]
fn sc08_empty_saved_list_and_invalid_clock_produce_no_writes() {
    assert!(select_promotable(true, "app.example.test", &HashSet::new(), 100.0, 14).is_none());
    assert!(select_promotable(true, "app.example.test", &saved(), f64::NAN, 14).is_none());
}

#[test]
fn eo01_environment_enables_background_timers_and_muted_autoplay_policy() {
    let env = build_env_spec(&paths("data/WebViewProfile"), &WebConfig::default());
    assert!(env
        .args
        .contains("--disable-backgrounding-occluded-windows"));
    assert!(env.args.contains("--disable-renderer-backgrounding"));
    assert!(env
        .args
        .contains("--autoplay-policy=no-user-gesture-required"));
}

#[test]
fn eo02_default_keeps_smartscreen_and_english_language() {
    let env = build_env_spec(&paths("data/WebViewProfile"), &WebConfig::default());
    assert!(!env.args.contains("msSmartScreenProtection"));
    assert_eq!(env.language, Some("en-US"));
}

#[test]
fn eo03_opt_out_emits_smartscreen_flag_without_global_scrollbar_override() {
    let config = WebConfig {
        smartscreen_checks: false,
        ..WebConfig::default()
    };
    let env = build_env_spec(&paths("data/WebViewProfile"), &config);
    assert!(env
        .args
        .ends_with("--disable-features=msSmartScreenProtection"));
    assert!(!env.args.contains("--hide-scrollbars"));
}

#[test]
fn eo04_uses_platform_portable_profile() {
    let paths = paths(r"C:\portable\data\WebViewProfile");
    assert_eq!(
        build_env_spec(&paths, &WebConfig::default()).user_data_dir,
        paths.web_profile_dir
    );
}

#[test]
fn pp01_installed_profile_path_comes_from_platform_paths() {
    let paths = paths(r"C:\profile-fixture\Pinlet\WebViewProfile");
    assert_eq!(
        build_env_spec(&paths, &WebConfig::default()).user_data_dir,
        paths.web_profile_dir
    );
}

#[test]
fn pp02_size_guard_checks_exact_threshold() {
    let directory =
        std::env::temp_dir().join(format!("pinlet-profile-size-{}", std::process::id()));
    profile::prepare(&directory).unwrap();
    let fixture = directory.join("fixture");
    let file = fs::File::create(&fixture).unwrap();
    file.set_len(1024 * 1024).unwrap();
    let at_limit = profile::exceeds_limit(&directory, 1);
    file.set_len(1024 * 1024 + 1).unwrap();
    let over_limit = profile::exceeds_limit(&directory, 1);
    drop(file);
    fs::remove_file(fixture).unwrap();
    fs::remove_dir(directory).unwrap();
    assert!(!at_limit.unwrap());
    assert!(over_limit.unwrap());
}

#[test]
fn pp03_profile_clear_distinguishes_active_and_cold() {
    let path = Path::new("data/WebViewProfile");
    assert_eq!(
        profile::plan_clear(path, ClearScope::AllSites, true, false),
        ClearPlan::ActiveProfile
    );
    assert_eq!(
        profile::plan_clear(path, ClearScope::AllSites, false, true),
        ClearPlan::ColdProfile(path.into())
    );
}

#[test]
fn pp04_site_clear_needs_an_active_cookie_manager() {
    let path = Path::new("data/WebViewProfile");
    let scope = ClearScope::Site("app.example.test".into());
    assert_eq!(
        profile::plan_clear(path, scope.clone(), true, false),
        ClearPlan::ActiveSite("app.example.test".into())
    );
    assert_eq!(
        profile::plan_clear(path, scope, false, true),
        ClearPlan::Unavailable
    );
    assert_eq!(
        profile::plan_clear(path, ClearScope::AllSites, false, false),
        ClearPlan::Unavailable
    );
}

fn geometry(live: bool) -> portal::PortalGeometry {
    portal::compute(&portal::PortalInput {
        viewport: SourceViewport {
            width_css: 1536,
            height_css: 730,
            dpr: 1.25,
            scrollbar_w_css: 15,
        },
        region: CssRect {
            x: 420.0,
            y: 96.0,
            w: 640.0,
            h: 360.0,
        },
        client: PhysSize::new(800, 450),
        strategy: ClipStrategy::VisualOffset,
        live,
        committed_k: Some(1.0),
    })
}

#[test]
fn pa01_final_orders_raster_bounds_and_composition() {
    let actual: Vec<_> = plan_apply(&geometry(false), GeometryCommit::Final).collect();
    assert_eq!(
        actual,
        [
            ApplyStep::RasterScale(1.25),
            ApplyStep::Bounds(PhysSize::new(1920, 913)),
            ApplyStep::Offset(PhysPoint { x: -525, y: -120 }),
            ApplyStep::Transform(1.0),
            ApplyStep::Clip(PhysSize::new(800, 450)),
            ApplyStep::Commit,
        ]
    );
}

#[test]
fn pa02_live_has_only_composition_steps() {
    let actual: Vec<_> = plan_apply(&geometry(true), GeometryCommit::Live).collect();
    assert_eq!(
        actual,
        [
            ApplyStep::Offset(PhysPoint { x: -420, y: -96 }),
            ApplyStep::Transform(1.25),
            ApplyStep::Clip(PhysSize::new(800, 450)),
            ApplyStep::Commit,
        ]
    );
}

#[test]
fn pa03_final_restores_identity_scale_when_within_the_raster_budget() {
    let planned = plan_apply(&geometry(false), GeometryCommit::Final)
        .find(|step| matches!(step, ApplyStep::Transform(_)));
    assert_eq!(planned, Some(ApplyStep::Transform(1.0)));
}

#[test]
fn pa04_clip_uses_client_size_instead_of_raster_bounds() {
    let mut geometry = geometry(true);
    geometry.clip = ScreenRect::new(0, 0, 12, 13);
    assert!(plan_apply(&geometry, GeometryCommit::Live)
        .any(|step| step == ApplyStep::Clip(PhysSize::new(12, 13))));
}

#[test]
fn pa05_both_paths_commit_once_after_all_mutations() {
    for commit in [GeometryCommit::Live, GeometryCommit::Final] {
        let actual: Vec<_> = plan_apply(&geometry(false), commit).collect();
        assert_eq!(actual.last(), Some(&ApplyStep::Commit));
        assert_eq!(
            actual
                .iter()
                .filter(|&&step| step == ApplyStep::Commit)
                .count(),
            1
        );
    }
}

#[test]
fn tb01_drop_removes_registrations_in_reverse_order() {
    let removed = Rc::new(RefCell::new(Vec::new()));
    let mut bag = TokenBag::default();
    for token in 1..=3 {
        let removed = Rc::clone(&removed);
        bag.push(move || removed.borrow_mut().push(token));
    }
    drop(bag);
    assert_eq!(*removed.borrow(), [3, 2, 1]);
}

#[test]
fn tb02_clear_then_drop_only_removes_each_registration_once() {
    let removed = Rc::new(RefCell::new(0));
    let callback = Rc::clone(&removed);
    let mut bag = TokenBag::default();
    bag.push(move || *callback.borrow_mut() += 1);
    bag.clear();
    bag.clear();
    drop(bag);
    assert_eq!(*removed.borrow(), 1);
}

#[test]
fn nv01_https_and_http_navigations_are_allowed() {
    assert!(navigation_allowed("https://example.test/view"));
    assert!(navigation_allowed("http://127.0.0.1:8765/static.html"));
}

#[test]
fn nv02_script_data_and_file_schemes_are_blocked() {
    for uri in [
        "javascript:void(0)",
        "data:text/html,fixture",
        "file:///fixture.html",
    ] {
        assert!(!navigation_allowed(uri));
    }
}

#[test]
fn nv03_navigation_requires_a_valid_host() {
    assert!(!navigation_allowed("https:///"));
    assert!(!navigation_allowed("https://bad.test\n"));
}

#[test]
fn nv04_user_popup_for_web_url_can_open_in_system_browser() {
    let target = popup_url("https://example.test/view", true).unwrap();
    assert_eq!(target.host(), "example.test");
}

#[test]
fn nv05_popups_with_unallowed_schemes_are_blocked() {
    assert!(popup_url("mailto:test@example.test", true).is_none());
}

#[test]
fn nv06_script_popup_without_a_user_gesture_is_blocked() {
    assert!(popup_url("https://example.test/view", false).is_none());
}

#[test]
fn nv07_pin_mode_denies_clipboard_read() {
    assert_eq!(
        permission_state(COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ, false),
        COREWEBVIEW2_PERMISSION_STATE_DENY
    );
}

#[test]
fn nv08_debug_clipboard_opt_in_is_limited_to_clipboard() {
    assert_eq!(
        permission_state(COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ, true),
        COREWEBVIEW2_PERMISSION_STATE_ALLOW
    );
    for permission in [
        COREWEBVIEW2_PERMISSION_KIND_CAMERA,
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION,
    ] {
        assert_eq!(
            permission_state(permission, true),
            COREWEBVIEW2_PERMISSION_STATE_DENY
        );
    }
}

#[test]
fn audio_wakeup_script_unmutes_and_plays_video_and_audio_elements() {
    assert!(WAKE_AUDIO_SCRIPT.contains("document.querySelectorAll('video,audio')"));
    assert!(WAKE_AUDIO_SCRIPT.contains("el.muted = false;"));
    assert!(WAKE_AUDIO_SCRIPT.contains("if (el.paused) el.play().catch(() => {});"));
}
