use pinlet_core::{
    controller::{AppCommand, AppEvent, WebCommand, WebEvent, WidgetAction, WidgetEvent},
    hotkey::HotkeyAction,
    web::input_mode::{
        next_mode, EnterVia, ExitReason, InputCtx, InputEffect, ModeRequest,
        WebInputMode::{Interactive, Pin},
    },
    widget::{Interaction, WidgetId},
};

use super::{enter, web_event, with_widgets};

fn ctx() -> InputCtx {
    InputCtx {
        interaction: Interaction::Normal,
        visible: true,
        health_ok: true,
        ime_composing: false,
        other_interactive: None,
    }
}

const ENTER: ModeRequest = ModeRequest::Enter(EnterVia::ContextMenu);
const EXIT: &[InputEffect] = &[
    InputEffect::SendMouseLeave,
    InputEffect::ReleaseMouseCapture,
    InputEffect::BlurWeb,
    InputEffect::GlowOff,
    InputEffect::RestoreNoActivate,
];

#[test]
fn t30_pin_enters_interactive_with_ordered_effects() {
    use InputEffect::*;
    let expected = vec![DropNoActivate, RequestForeground, FocusWeb, GlowOn];
    assert_eq!(
        next_mode(Pin, ENTER, &ctx()),
        (Interactive, expected.clone())
    );
    assert_eq!(
        next_mode(
            Pin,
            ENTER,
            &InputCtx {
                interaction: Interaction::Locked,
                ..ctx()
            }
        ),
        (Interactive, expected)
    );
}

#[test]
fn t31_click_through_prevents_interactive_and_reducer_warns() {
    let c = InputCtx {
        interaction: Interaction::ClickThrough,
        ..ctx()
    };
    assert_eq!(next_mode(Pin, ENTER, &c), (Pin, vec![]));
    let mut ctrl = with_widgets(1);
    ctrl.handle(AppEvent::Widget {
        id: WidgetId(1),
        event: WidgetEvent::ContextAction(WidgetAction::SetInteraction(Interaction::ClickThrough)),
    });
    let commands = enter(&mut ctrl, 1);
    assert!(
        matches!(commands.as_slice(), [AppCommand::Toast(_, message)] if message.contains("click-through"))
    );
}

#[test]
fn t32_hidden_widget_stays_pin() {
    assert_eq!(
        next_mode(
            Pin,
            ENTER,
            &InputCtx {
                visible: false,
                ..ctx()
            }
        ),
        (Pin, vec![])
    );
}

#[test]
fn t33_unhealthy_widget_stays_pin() {
    assert_eq!(
        next_mode(
            Pin,
            ENTER,
            &InputCtx {
                health_ok: false,
                ..ctx()
            }
        ),
        (Pin, vec![])
    );
}

#[test]
fn t34_entering_a_second_widget_exits_the_first_in_the_same_reduction() {
    let mut c = with_widgets(2);
    enter(&mut c, 1);
    let commands = enter(&mut c, 2);
    assert!(matches!(commands.as_slice(), [
        AppCommand::Web(WebCommand::SetInputMode { id: WidgetId(1), mode: Pin, effects }),
        AppCommand::Web(WebCommand::SetInputMode { id: WidgetId(2), mode: Interactive, .. }),
    ] if effects == EXIT));
    assert_eq!(c.state().web.interactive, Some(WidgetId(2)));
}

#[test]
fn t35_escape_exits_and_restores_previous_foreground() {
    let (next, effects) = next_mode(Interactive, ModeRequest::Exit(ExitReason::EscKey), &ctx());
    assert_eq!(next, Pin);
    assert_eq!(&effects[..5], EXIT);
    assert_eq!(effects[5..], [InputEffect::RestorePreviousForeground]);
}

#[test]
fn t36_escape_during_ime_stays_interactive() {
    assert_eq!(
        next_mode(
            Interactive,
            ModeRequest::Exit(ExitReason::EscKey),
            &InputCtx {
                ime_composing: true,
                ..ctx()
            }
        ),
        (Interactive, vec![])
    );
}

#[test]
fn t37_focus_loss_exits_without_restoring_previous_foreground() {
    assert_eq!(
        next_mode(
            Interactive,
            ModeRequest::Exit(ExitReason::FocusLost),
            &ctx()
        ),
        (Pin, EXIT.to_vec())
    );
}

#[test]
fn t38_menu_and_hotkey_toggles_restore_previous_foreground() {
    for reason in [ExitReason::MenuToggle, ExitReason::HotkeyToggle] {
        let mut effects = EXIT.to_vec();
        effects.push(InputEffect::RestorePreviousForeground);
        assert_eq!(
            next_mode(Interactive, ModeRequest::Exit(reason), &ctx()),
            (Pin, effects)
        );
    }
}

#[test]
fn t39_forced_exits_clear_focus_and_capture_without_restoring_foreground() {
    for reason in [
        ExitReason::ClickThroughEnabled,
        ExitReason::Hidden,
        ExitReason::WidgetClosing,
        ExitReason::EngineLost,
        ExitReason::OtherWidgetEntered,
    ] {
        assert_eq!(
            next_mode(Interactive, ModeRequest::Exit(reason), &ctx()),
            (Pin, EXIT.to_vec())
        );
    }
}

#[test]
fn t40_foreground_acquired_keeps_interactive() {
    assert_eq!(
        next_mode(Interactive, ModeRequest::ForegroundAcquired, &ctx()),
        (Interactive, vec![])
    );
}

#[test]
fn t41_foreground_denied_rolls_back_and_warns_once() {
    let expected = vec![
        InputEffect::GlowOff,
        InputEffect::BlurWeb,
        InputEffect::RestoreNoActivate,
    ];
    assert_eq!(
        next_mode(Interactive, ModeRequest::ForegroundDenied, &ctx()),
        (Pin, expected)
    );
    let mut c = with_widgets(1);
    let deny = WebEvent::Mode {
        id: WidgetId(1),
        req: ModeRequest::ForegroundDenied,
    };
    enter(&mut c, 1);
    let first = web_event(&mut c, deny.clone());
    assert!(first.iter().any(|cmd| matches!(cmd, AppCommand::Toast(..))));
    enter(&mut c, 1);
    let second = web_event(&mut c, deny);
    assert!(!second
        .iter()
        .any(|cmd| matches!(cmd, AppCommand::Toast(..))));
    assert_eq!(c.state().web.interactive, None);
}

#[test]
fn t42_stale_foreground_events_in_pin_do_nothing() {
    for req in [
        ModeRequest::ForegroundAcquired,
        ModeRequest::ForegroundDenied,
    ] {
        assert_eq!(next_mode(Pin, req, &ctx()), (Pin, vec![]));
    }
}

#[test]
fn t43_exiting_pin_is_idempotent() {
    assert_eq!(
        next_mode(Pin, ModeRequest::Exit(ExitReason::EngineLost), &ctx()),
        (Pin, vec![])
    );
}

#[test]
fn t44_ime_flag_updates_in_reducer_without_mode_effects() {
    let mut c = with_widgets(1);
    enter(&mut c, 1);
    for flag in [true, false] {
        let request = ModeRequest::ImeComposing(flag);
        assert_eq!(next_mode(Pin, request, &ctx()), (Pin, vec![]));
        assert_eq!(
            next_mode(Interactive, request, &ctx()),
            (Interactive, vec![])
        );
        assert!(web_event(
            &mut c,
            WebEvent::Mode {
                id: WidgetId(1),
                req: request
            }
        )
        .is_empty());
        assert_eq!(c.state().web.ime_composing.contains(&WidgetId(1)), flag);
    }
}

#[test]
fn t45_duplicate_enter_has_no_effect() {
    assert_eq!(next_mode(Interactive, ENTER, &ctx()), (Interactive, vec![]));
}

#[test]
fn t46_interactive_hotkey_resolves_target_via_platform() {
    let commands = with_widgets(0).handle(AppEvent::Hotkey(HotkeyAction::ToggleWebInteractive));
    assert!(matches!(
        commands.as_slice(),
        [AppCommand::Web(WebCommand::ToggleInteractiveAtCursor)]
    ));
}

#[test]
fn t47_mode_request_updates_reducer_and_emits_set_input_mode() {
    let mut c = with_widgets(1);
    let commands = enter(&mut c, 1);
    assert!(
        matches!(commands.as_slice(), [AppCommand::Web(WebCommand::SetInputMode {
        id: WidgetId(1), mode: Interactive, effects,
    })] if effects.last() == Some(&InputEffect::GlowOn))
    );
    assert_eq!(c.state().web.modes[&WidgetId(1)], Interactive);
    assert_eq!(c.state().web.interactive, Some(WidgetId(1)));
}

#[test]
fn t48_click_through_exits_before_the_widget_patch() {
    for trigger in [
        AppEvent::Widget {
            id: WidgetId(1),
            event: WidgetEvent::ContextAction(WidgetAction::SetInteraction(
                Interaction::ClickThrough,
            )),
        },
        AppEvent::Hotkey(HotkeyAction::ToggleClickThroughAll),
    ] {
        let mut c = with_widgets(1);
        enter(&mut c, 1);
        let commands = c.handle(trigger);
        assert!(matches!(&commands[..2], [
            AppCommand::Web(WebCommand::SetInputMode { id: WidgetId(1), mode: Pin, .. }),
            AppCommand::ApplyWidgetPatch { patch, .. }
        ] if patch.interaction == Some(Interaction::ClickThrough)));
        assert_eq!(c.state().web.interactive, None);
    }
}

#[test]
fn t49_hide_all_exits_before_hiding() {
    let mut c = with_widgets(1);
    enter(&mut c, 1);
    let commands = c.handle(AppEvent::Hotkey(HotkeyAction::ToggleVisibilityAll));
    assert!(matches!(&commands[..2], [
        AppCommand::Web(WebCommand::SetInputMode { mode: Pin, .. }),
        AppCommand::ApplyWidgetPatch { patch, .. }
    ] if patch.visible == Some(false)));
}
