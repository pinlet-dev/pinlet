use pinlet_core::{
    controller::{AppCommand, AppController, PlatformCapabilities, TrayCommand},
    geometry::{MonitorId, MonitorInfo, VirtualDesktop},
};

use crate::cli::Options;

use super::*;

fn desktop() -> VirtualDesktop {
    VirtualDesktop {
        monitors: vec![MonitorInfo {
            id: MonitorId(1),
            name: "Fixture".to_owned(),
            bounds: ScreenRect::new(-1280, 0, 1280, 800),
            work_area: ScreenRect::new(-1280, 0, 1280, 760),
            dpi: 120,
            scale: 1.25,
            is_primary: true,
            refresh_hz: 60.0,
        }],
    }
}

fn widget(id: u64, frame: ScreenRect) -> WidgetState {
    let debug = Options::parse(
        [
            "--debug-web-clip",
            "http://127.0.0.1:8765/static.html",
            "--viewport",
            "1200x800",
            "--region",
            "200,100,320,200",
        ]
        .map(std::ffi::OsString::from),
    )
    .unwrap()
    .debug_web
    .unwrap();
    WidgetState::from_web_clip(WidgetId(id), debug.clip, frame, 1.0, &Default::default(), 0)
}

fn restore(mode: WebRestoreMode, widget: WidgetState) -> (AppController, Vec<AppCommand>) {
    let mut config = AppConfig::default();
    config.general.restore_widgets_on_start = true;
    config.web.restore_mode = mode;
    let mut controller = AppController::new(config, desktop());
    controller.set_capabilities(PlatformCapabilities {
        web_widgets: true,
        ..Default::default()
    });
    controller.set_restored_widgets(vec![widget]);
    let commands = controller.handle(AppEvent::Boot {
        autostart_launch: false,
    });
    (controller, commands)
}

fn create_command(cmds: Vec<AppCommand>) -> Option<WebCreate> {
    cmds.into_iter().find_map(|command| match command {
        AppCommand::Web(WebCommand::Create(create)) => Some(*create),
        _ => None,
    })
}

#[test]
fn rs01_immediate_restores_the_saved_clip_without_a_handoff() {
    let state = widget(1, ScreenRect::new(-1200, 48, 320, 200));
    let (_, commands) = restore(WebRestoreMode::Immediate, state.clone());
    let create = create_command(commands).unwrap();
    assert_eq!(create.state, state);
    assert!(create.handoff.is_none() && create.cookies.is_empty());
}

#[test]
fn rs02_dormant_enters_registry_and_only_loads_on_tray_request() {
    let saved = widget(1, ScreenRect::new(-1200, 48, 320, 200));
    let (mut controller, commands) = restore(WebRestoreMode::Dormant, saved.clone());
    assert!(create_command(commands).is_none());
    assert!(dormant(controller.state().widgets().get(saved.id).unwrap()));
    let create =
        create_command(controller.handle(AppEvent::Tray(TrayCommand::ShowWidget(saved.id))))
            .unwrap();
    assert!(create.state.visible);
    assert_eq!(create.state.id, saved.id);
    assert!(!dormant(&create.state));
}

#[test]
fn rs03_restore_staggers_native_creation_after_the_environment_warms() {
    let now = Instant::now();
    let mut executor = WebExecutor::default();
    for id in 1..=3 {
        let (_, commands) = restore(
            WebRestoreMode::Immediate,
            widget(id, ScreenRect::new(-1200, 48, 320, 200)),
        );
        executor.enqueue_restore(create_command(commands).unwrap(), now);
    }
    let id_at = |executor: &mut WebExecutor, time, phase| {
        executor.take_restore(time, phase).map(|req| req.state.id)
    };
    assert_eq!(
        id_at(&mut executor, now, WebEngineState::Cold),
        Some(WidgetId(1))
    );
    let warm = now + Duration::from_millis(600);
    assert_eq!(id_at(&mut executor, warm, WebEngineState::Warming), None);
    assert_eq!(id_at(&mut executor, warm, WebEngineState::Warm), None);
    assert_eq!(
        id_at(
            &mut executor,
            warm + Duration::from_millis(149),
            WebEngineState::Warm
        ),
        None
    );
    assert_eq!(
        id_at(&mut executor, warm + RESTORE_SPACING, WebEngineState::Warm),
        Some(WidgetId(2))
    );
    assert_eq!(
        id_at(
            &mut executor,
            warm + RESTORE_SPACING * 2,
            WebEngineState::Warm
        ),
        Some(WidgetId(3))
    );
}

#[test]
fn rs04_restore_clamps_only_window_frame_and_keeps_css_region() {
    let saved = widget(1, ScreenRect::new(-2400, -400, 320, 200));
    let (_, commands) = restore(WebRestoreMode::Immediate, saved.clone());
    let create = create_command(commands).unwrap();
    assert_eq!(
        create.state.frame,
        desktop().clamp_rect_visible(&saved.frame)
    );
    assert_eq!(create.state.web_clip(), saved.web_clip());
}
