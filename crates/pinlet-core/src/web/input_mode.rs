use crate::widget::{Interaction, WidgetId};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum WebInputMode {
    #[default]
    Pin,
    Interactive,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EnterVia {
    ContextMenu,
    Hotkey,
    Tray,
    Picker,
    Toolbar,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ExitReason {
    EscKey,
    FocusLost,
    MenuToggle,
    HotkeyToggle,
    ClickThroughEnabled,
    Hidden,
    OtherWidgetEntered,
    WidgetClosing,
    EngineLost,
    ForegroundDenied,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ModeRequest {
    Enter(EnterVia),
    Exit(ExitReason),
    ForegroundAcquired,
    ForegroundDenied,
    ImeComposing(bool),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InputEffect {
    DropNoActivate,
    RestoreNoActivate,
    RequestForeground,
    FocusWeb,
    BlurWeb,
    ReleaseMouseCapture,
    SendMouseLeave,
    GlowOn,
    GlowOff,
    RestorePreviousForeground,
}

pub struct InputCtx {
    pub interaction: Interaction,
    pub visible: bool,
    pub health_ok: bool,
    pub ime_composing: bool,
    pub other_interactive: Option<WidgetId>,
}

pub fn next_mode(
    cur: WebInputMode,
    req: ModeRequest,
    ctx: &InputCtx,
) -> (WebInputMode, Vec<InputEffect>) {
    use InputEffect::*;
    use WebInputMode::{Interactive, Pin};

    match (cur, req) {
        (Pin, ModeRequest::Enter(_))
            if ctx.interaction != Interaction::ClickThrough && ctx.visible && ctx.health_ok =>
        {
            (
                Interactive,
                vec![DropNoActivate, RequestForeground, FocusWeb, GlowOn],
            )
        }
        (Interactive, ModeRequest::Exit(ExitReason::EscKey)) if ctx.ime_composing => {
            (Interactive, Vec::new())
        }
        (
            Interactive,
            ModeRequest::ForegroundDenied | ModeRequest::Exit(ExitReason::ForegroundDenied),
        ) => (Pin, vec![GlowOff, BlurWeb, RestoreNoActivate]),
        (Interactive, ModeRequest::Exit(reason)) => {
            let mut effects = vec![
                SendMouseLeave,
                ReleaseMouseCapture,
                BlurWeb,
                GlowOff,
                RestoreNoActivate,
            ];
            if matches!(
                reason,
                ExitReason::EscKey | ExitReason::MenuToggle | ExitReason::HotkeyToggle
            ) {
                effects.push(RestorePreviousForeground);
            }
            (Pin, effects)
        }
        (
            Pin,
            ModeRequest::Enter(_)
            | ModeRequest::Exit(_)
            | ModeRequest::ForegroundAcquired
            | ModeRequest::ForegroundDenied
            | ModeRequest::ImeComposing(_),
        )
        | (
            Interactive,
            ModeRequest::Enter(_) | ModeRequest::ForegroundAcquired | ModeRequest::ImeComposing(_),
        ) => (cur, Vec::new()),
    }
}
