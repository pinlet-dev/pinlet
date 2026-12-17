use pinlet_core::web::input_mode::InputEffect;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::{GetLastError, SetLastError, ERROR_SUCCESS, HWND},
        System::Threading::{AttachThreadInput, GetCurrentThreadId},
        UI::{Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
    },
};

use super::activation::foreground;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Win32Step {
    NoActivate(bool),
    Foreground,
    FocusPage,
    BlurPage,
    ReleaseCapture,
    MouseLeave,
    Glow(bool),
    RestoreForeground,
}

pub(super) fn plan_effects(effects: &[InputEffect]) -> Vec<Win32Step> {
    effects
        .iter()
        .map(|effect| match effect {
            InputEffect::DropNoActivate => Win32Step::NoActivate(false),
            InputEffect::RestoreNoActivate => Win32Step::NoActivate(true),
            InputEffect::RequestForeground => Win32Step::Foreground,
            InputEffect::FocusWeb => Win32Step::FocusPage,
            InputEffect::BlurWeb => Win32Step::BlurPage,
            InputEffect::ReleaseMouseCapture => Win32Step::ReleaseCapture,
            InputEffect::SendMouseLeave => Win32Step::MouseLeave,
            InputEffect::GlowOn => Win32Step::Glow(true),
            InputEffect::GlowOff => Win32Step::Glow(false),
            InputEffect::RestorePreviousForeground => Win32Step::RestoreForeground,
        })
        .collect()
}

pub(super) fn set_no_activate(hwnd: HWND, enabled: bool) -> Result<()> {
    // SAFETY: This updates only WS_EX_NOACTIVATE on the live UI-thread window.
    unsafe {
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let bit = WS_EX_NOACTIVATE.0 as isize;
        let next = if enabled {
            current | bit
        } else {
            current & !bit
        };
        SetLastError(ERROR_SUCCESS);
        if current != next
            && SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next) == 0
            && GetLastError() != ERROR_SUCCESS
        {
            return Err(Error::from_thread());
        }
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
    }
}

pub(super) fn request_foreground(hwnd: HWND) -> bool {
    if foreground() == hwnd || set_foreground(hwnd) {
        return true;
    }
    // SAFETY: Both IDs refer to the UI thread or to the window manager's current foreground.
    let (current, previous) = unsafe {
        (
            GetCurrentThreadId(),
            GetWindowThreadProcessId(foreground(), None),
        )
    };
    if previous == 0 || previous == current {
        return false;
    }
    // SAFETY: Attach only these two input queues during the foreground request and
    // detach them on every path after a successful attach.
    unsafe {
        if !AttachThreadInput(current, previous, true).as_bool() {
            return false;
        }
        let focused = set_foreground(hwnd);
        let _ = AttachThreadInput(current, previous, false);
        focused
    }
}

fn set_foreground(hwnd: HWND) -> bool {
    // SAFETY: All callers request foreground for a live, explicit UI target.
    unsafe { SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd }
}

pub(super) fn focus_page(hwnd: HWND, controller: &ICoreWebView2Controller) -> Result<()> {
    // SAFETY: The parent and the controller are owned by the current STA.
    unsafe {
        let _ = SetFocus(Some(hwnd));
        controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
    }
}

pub(super) fn clear_focus(hwnd: HWND) {
    if foreground() == hwnd {
        // SAFETY: A null HWND clears focus from this input queue.
        let _ = unsafe { SetFocus(None) };
    }
}

pub(super) fn restore_previous(hwnd: HWND, previous: HWND) {
    if hwnd != previous && foreground() == hwnd {
        // SAFETY: Validate the saved external HWND before attempting a best-effort restore.
        if unsafe { IsWindow(Some(previous)) }.as_bool() {
            let _ = set_foreground(previous);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pinlet_core::{
        web::input_mode::{next_mode, EnterVia, ExitReason, InputCtx, ModeRequest, WebInputMode},
        widget::Interaction,
    };

    fn plan(mode: WebInputMode, req: ModeRequest) -> Vec<Win32Step> {
        let context = InputCtx {
            interaction: Interaction::Normal,
            visible: true,
            health_ok: true,
            ime_composing: false,
            other_interactive: None,
        };
        plan_effects(&next_mode(mode, req, &context).1)
    }

    #[test]
    fn fx01_remove_noactivate_before_foreground_then_focus_and_glow() {
        assert_eq!(
            plan(WebInputMode::Pin, ModeRequest::Enter(EnterVia::Hotkey)),
            [
                Win32Step::NoActivate(false),
                Win32Step::Foreground,
                Win32Step::FocusPage,
                Win32Step::Glow(true)
            ]
        );
    }
    #[test]
    fn fx02_escape_clears_pointer_and_blurs_before_restoring_styles() {
        assert_eq!(
            plan(
                WebInputMode::Interactive,
                ModeRequest::Exit(ExitReason::EscKey)
            ),
            [
                Win32Step::MouseLeave,
                Win32Step::ReleaseCapture,
                Win32Step::BlurPage,
                Win32Step::Glow(false),
                Win32Step::NoActivate(true),
                Win32Step::RestoreForeground
            ]
        );
    }
    #[test]
    fn fx03_click_outside_does_not_restore_the_previous_foreground() {
        let steps = plan(
            WebInputMode::Interactive,
            ModeRequest::Exit(ExitReason::FocusLost),
        );
        assert_eq!(steps.last(), Some(&Win32Step::NoActivate(true)));
        assert!(!steps.contains(&Win32Step::RestoreForeground));
    }
    #[test]
    fn fx04_failed_activation_rolls_back_focus_chrome_and_style() {
        assert_eq!(
            plan(WebInputMode::Interactive, ModeRequest::ForegroundDenied),
            [
                Win32Step::Glow(false),
                Win32Step::BlurPage,
                Win32Step::NoActivate(true)
            ]
        );
    }
    #[test]
    fn fx05_foreground_restore_is_last_for_an_explicit_toggle() {
        for reason in [ExitReason::MenuToggle, ExitReason::HotkeyToggle] {
            assert_eq!(
                plan(WebInputMode::Interactive, ModeRequest::Exit(reason)).last(),
                Some(&Win32Step::RestoreForeground)
            );
        }
    }
}
