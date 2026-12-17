mod lifecycle;
mod selection;
mod widgets;

use crate::{
    config::AppConfig,
    geometry::{MonitorId, MonitorInfo, ScreenRect, VirtualDesktop},
    hotkey::{HotkeyAction, Modifiers},
    widget::{LiveSource, WidgetId, WidgetMode, WidgetState},
};

use super::*;

const REGION: ScreenRect = ScreenRect::new(-2300, 100, 100, 80);
const PRIMARY: ScreenRect = ScreenRect::new(0, 0, 1920, 1080);

fn monitor(id: u64, bounds: ScreenRect) -> MonitorInfo {
    MonitorInfo {
        id: MonitorId(id),
        name: format!("Display {id}"),
        bounds,
        work_area: bounds,
        dpi: if id == 1 { 96 } else { 144 },
        scale: if id == 1 { 1.0 } else { 1.5 },
        is_primary: id == 1,
        refresh_hz: 60.0,
    }
}

fn desktop() -> VirtualDesktop {
    VirtualDesktop {
        monitors: vec![
            monitor(2, ScreenRect::new(-2560, 0, 2560, 1440)),
            monitor(1, PRIMARY),
        ],
    }
}

fn boot() -> AppEvent {
    AppEvent::Boot {
        autostart_launch: false,
    }
}

fn running(config: AppConfig) -> AppController {
    let mut controller = AppController::new(config, desktop());
    controller.handle(boot());
    assert_eq!(controller.state().lifecycle(), Lifecycle::Running);
    controller
}

fn with_widgets(mut config: AppConfig, widgets: Vec<WidgetState>) -> AppController {
    config.general.restore_widgets_on_start = true;
    let mut controller = AppController::new(config, desktop());
    controller.set_restored_widgets(widgets);
    controller.handle(boot());
    controller
}

fn widget(id: u64, live: bool) -> WidgetState {
    let mode = if live {
        WidgetMode::Live(LiveSource::ScreenRegion {
            monitor: MonitorId(2),
            rect: REGION,
        })
    } else {
        WidgetMode::Snapshot
    };
    WidgetState::from_selection(WidgetId(id), REGION, mode, &Default::default(), 123)
}

fn begin() -> AppEvent {
    AppEvent::Hotkey(HotkeyAction::BeginSelection)
}

fn selected(modifiers: Modifiers) -> AppEvent {
    AppEvent::Selection(SelectionOutcome::Completed {
        monitor: MonitorId(2),
        rect: REGION,
        modifiers,
        window_hint: None,
    })
}

fn widget_event(id: u64, event: WidgetEvent) -> AppEvent {
    AppEvent::Widget {
        id: WidgetId(id),
        event,
    }
}

fn context(id: u64, action: WidgetAction) -> AppEvent {
    widget_event(id, WidgetEvent::ContextAction(action))
}

fn stream(id: u64, status: StreamStatus) -> AppEvent {
    AppEvent::Stream {
        id: WidgetId(id),
        status,
    }
}
