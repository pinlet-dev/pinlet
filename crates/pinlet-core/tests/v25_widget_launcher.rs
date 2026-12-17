//! Unit tests for Pinlet dual Live Widget launcher styles, smart URL/search resolution,
//! configuration serde defaults, immediate persistence, and localized launcher strings.

use pinlet_core::{
    config::{AppConfig, WidgetLauncherStyle},
    controller::{AppCommand, AppController, AppEvent, PlatformCapabilities},
    geometry::{MonitorId, MonitorInfo, ScreenRect, VirtualDesktop},
    i18n::AppLanguage,
    web::{resolve_launcher_input, WebUrl},
};

fn desktop() -> VirtualDesktop {
    let bounds = ScreenRect::new(0, 0, 1920, 1080);
    VirtualDesktop {
        monitors: vec![MonitorInfo {
            id: MonitorId(1),
            name: "Primary".into(),
            bounds,
            work_area: bounds,
            dpi: 96,
            scale: 1.0,
            is_primary: true,
            refresh_hz: 60.0,
        }],
    }
}

#[test]
fn resolve_launcher_input_handles_empty_and_whitespace() {
    assert_eq!(resolve_launcher_input(""), None);
    assert_eq!(resolve_launcher_input("   \t\r\n  "), None);
}

#[test]
fn resolve_launcher_input_passes_through_http_and_https_urls() {
    assert_eq!(
        resolve_launcher_input("https://github.com/trending?since=daily"),
        Some("https://github.com/trending?since=daily".to_owned())
    );
    assert_eq!(
        resolve_launcher_input("  http://localhost:8080/api/v1  "),
        Some("http://localhost:8080/api/v1".to_owned())
    );
    assert_eq!(
        resolve_launcher_input("https://example.com:8443/path#sec"),
        Some("https://example.com:8443/path#sec".to_owned())
    );
}

#[test]
fn resolve_launcher_input_completes_bare_domains_and_ipv4() {
    assert_eq!(
        resolve_launcher_input("google.com"),
        Some("https://google.com".to_owned())
    );
    assert_eq!(
        resolve_launcher_input("github.com/trending"),
        Some("https://github.com/trending".to_owned())
    );
    assert_eq!(
        resolve_launcher_input("x.com"),
        Some("https://x.com".to_owned())
    );
    assert_eq!(
        resolve_launcher_input("  sub.domain.co.uk/docs?q=1  "),
        Some("https://sub.domain.co.uk/docs?q=1".to_owned())
    );
    assert_eq!(
        resolve_launcher_input("192.168.1.10:8080/status"),
        Some("https://192.168.1.10:8080/status".to_owned())
    );
}

#[test]
fn resolve_launcher_input_completes_local_loopback_with_http() {
    assert_eq!(
        resolve_launcher_input("localhost"),
        Some("http://localhost".to_owned())
    );
    assert_eq!(
        resolve_launcher_input("localhost:3000/dashboard"),
        Some("http://localhost:3000/dashboard".to_owned())
    );
    assert_eq!(
        resolve_launcher_input("127.0.0.1"),
        Some("http://127.0.0.1".to_owned())
    );
    assert_eq!(
        resolve_launcher_input("127.0.0.1:5173/app"),
        Some("http://127.0.0.1:5173/app".to_owned())
    );
    assert_eq!(
        resolve_launcher_input("[::1]:8000"),
        Some("http://[::1]:8000".to_owned())
    );
}

#[test]
fn resolve_launcher_input_encodes_english_and_chinese_search_queries() {
    let en = resolve_launcher_input("rust async runtime").unwrap();
    assert_eq!(en, "https://www.google.com/search?q=rust%20async%20runtime");
    assert!(WebUrl::parse(&en).is_ok());

    let zh = resolve_launcher_input("北京 天气+预报").unwrap();
    assert_eq!(
        zh,
        "https://www.google.com/search?q=%E5%8C%97%E4%BA%AC%20%E5%A4%A9%E6%B0%94%2B%E9%A2%84%E6%8A%A5"
    );
    assert!(WebUrl::parse(&zh).is_ok());

    // Single keyword, version numbers, and emails must go to search rather than failing as URLs.
    assert_eq!(
        resolve_launcher_input("pinlet"),
        Some("https://www.google.com/search?q=pinlet".to_owned())
    );
    assert_eq!(
        resolve_launcher_input("v2.5"),
        Some("https://www.google.com/search?q=v2.5".to_owned())
    );
    assert_eq!(
        resolve_launcher_input("user@example.com"),
        Some("https://www.google.com/search?q=user%40example.com".to_owned())
    );
}

#[test]
fn widget_launcher_style_defaults_to_compact_bar_and_round_trips_in_toml() {
    let default_cfg: AppConfig = toml::from_str("").unwrap();
    assert_eq!(
        default_cfg.general.widget_launcher_style,
        WidgetLauncherStyle::CompactBar
    );

    let full_cfg: AppConfig = toml::from_str(
        r#"
[general]
widget_launcher_style = "full_workspace"
"#,
    )
    .unwrap();
    assert_eq!(
        full_cfg.general.widget_launcher_style,
        WidgetLauncherStyle::FullWorkspace
    );

    let encoded = toml::to_string(&full_cfg).unwrap();
    assert!(encoded.contains("widget_launcher_style = \"full_workspace\""));
    let decoded: AppConfig = toml::from_str(&encoded).unwrap();
    assert_eq!(decoded, full_cfg);

    let compact_cfg: AppConfig = toml::from_str(
        r#"
[general]
widget_launcher_style = "compact_bar"
"#,
    )
    .unwrap();
    assert_eq!(
        compact_cfg.general.widget_launcher_style,
        WidgetLauncherStyle::CompactBar
    );
}

#[test]
fn changing_widget_launcher_style_persists_config_immediately() {
    let mut ctrl = AppController::new(AppConfig::default(), desktop());
    ctrl.set_capabilities(PlatformCapabilities {
        web_widgets: true,
        ..Default::default()
    });
    ctrl.handle(AppEvent::Boot {
        autostart_launch: false,
    });

    let mut updated = ctrl.state().config().clone();
    updated.general.widget_launcher_style = WidgetLauncherStyle::FullWorkspace;
    let cmds = ctrl.handle(AppEvent::SettingsChanged(Box::new(updated)));
    assert!(cmds.iter().any(|cmd| matches!(
        cmd,
        AppCommand::PersistConfigNow(cfg)
            if cfg.general.widget_launcher_style == WidgetLauncherStyle::FullWorkspace
    )));
}

#[test]
fn all_languages_provide_launcher_style_and_placeholder_translations() {
    assert_eq!(
        AppLanguage::ZhCn
            .resolve(None)
            .strings()
            .launcher_input_placeholder,
        "请输入网址或搜索内容..."
    );
    assert_eq!(
        AppLanguage::ZhTw
            .resolve(None)
            .strings()
            .launcher_input_placeholder,
        "請輸入網址或搜尋內容..."
    );
    assert_eq!(
        AppLanguage::EnUs
            .resolve(None)
            .strings()
            .launcher_input_placeholder,
        "Enter URL or search..."
    );

    for lang in AppLanguage::ALL {
        let s = lang.resolve(Some("en-US")).strings();
        for text in [
            s.launcher_input_placeholder,
            s.widget_launcher_style,
            s.launcher_style_compact_title,
            s.launcher_style_compact_desc,
            s.launcher_style_workspace_title,
            s.launcher_style_workspace_desc,
        ] {
            assert!(!text.is_empty(), "empty launcher translation for {lang:?}");
        }
    }
}
