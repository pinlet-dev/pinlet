use pinlet_core::{
    config::{AppConfig, WidgetDefaults},
    controller::{AppCommand, AppController, AppEvent, PlatformCapabilities, WebCommand, WebEvent},
    geometry::ScreenRect,
    hotkey::HotkeyAction,
    web::input_mode::{EnterVia, ModeRequest, WebInputMode},
    widget::{WidgetId, WidgetState},
};

use super::{desktop, spec};

#[path = "reducer_focus.rs"]
mod focus;
#[path = "reducer_intake.rs"]
mod intake;
#[path = "reducer_lifecycle.rs"]
mod lifecycle;

fn configured(config: AppConfig, web: bool) -> AppController {
    let mut controller = AppController::new(config, desktop());
    controller.set_capabilities(PlatformCapabilities {
        web_widgets: web,
        companion_ingress: web,
        ..Default::default()
    });
    controller
}

fn boot(controller: &mut AppController) -> Vec<AppCommand> {
    controller.handle(AppEvent::Boot {
        autostart_launch: false,
    })
}

fn running(web: bool, companion: bool) -> AppController {
    let mut config = AppConfig::default();
    config.web.companion.enabled = companion;
    let mut controller = configured(config, web);
    boot(&mut controller);
    controller
}

fn widget(id: u64) -> WidgetState {
    WidgetState::from_web_clip(
        WidgetId(id),
        spec(),
        ScreenRect::new(120, 40, 800, 450),
        1.25,
        &WidgetDefaults::default(),
        50,
    )
}

fn with_widgets(count: u64) -> AppController {
    from_widgets((1..=count).map(widget).collect(), false)
}

fn from_widgets(widgets: Vec<WidgetState>, companion: bool) -> AppController {
    let mut config = AppConfig::default();
    config.general.restore_widgets_on_start = true;
    config.web.companion.enabled = companion;
    let mut c = configured(config, true);
    let ids: Vec<_> = widgets.iter().map(|widget| widget.id).collect();
    c.set_restored_widgets(widgets);
    boot(&mut c);
    for id in ids {
        web_event(&mut c, WebEvent::Created { id });
    }
    c
}

fn web_event(c: &mut AppController, event: WebEvent) -> Vec<AppCommand> {
    c.handle(AppEvent::Web(event))
}

fn enter(c: &mut AppController, id: u64) -> Vec<AppCommand> {
    web_event(
        c,
        WebEvent::Mode {
            id: WidgetId(id),
            req: ModeRequest::Enter(EnterVia::ContextMenu),
        },
    )
}

#[allow(dead_code)]
fn begin_picker(c: &mut AppController) -> Vec<AppCommand> {
    c.handle(AppEvent::Hotkey(HotkeyAction::BeginWebSelection));
    web_event(
        c,
        WebEvent::ClipboardText(Some("https://example.test".into())),
    )
}

fn created_id(commands: &[AppCommand]) -> WidgetId {
    commands
        .iter()
        .find_map(|c| {
            if let AppCommand::Web(WebCommand::Create(create)) = c {
                Some(create.state.id)
            } else {
                None
            }
        })
        .unwrap()
}

fn assert_mode(commands: &[AppCommand], id: u64, mode: WebInputMode) {
    assert!(commands.iter().any(|command| matches!(command,
        AppCommand::Web(WebCommand::SetInputMode { id: WidgetId(found), mode: value, .. })
        if *found == id && *value == mode)));
}
