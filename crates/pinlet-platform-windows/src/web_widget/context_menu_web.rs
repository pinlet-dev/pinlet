//! Clean right-click context menu for independent `WebWidget` windows.
//!
//! All interactive, topmost, audio, and navigation actions live here so the floating widget edges stay clean:
//! - Interactive edit / Exit interactive
//! - Always on top (native `MF_CHECKED` toggle)
//! - Enable sound / Mute
//! - Reload
//! - Back
//! - Reset scale
//! - Close

use pinlet_core::{
    controller::{WebWidgetAction, WidgetAction},
    geometry::PhysPoint,
    i18n::I18nStrings,
};
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::{
            PostMessageW, TrackPopupMenuEx, MF_CHECKED, MF_ENABLED, MF_GRAYED, TPM_NOANIMATION,
            TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL,
        },
    },
};

use crate::win_util::raii::OwnedMenu;

const INTERACTIVE: u32 = 100;
const RELOAD: u32 = 101;
const BACK: u32 = 102;
const RESET_SCALE: u32 = 103;
const CLOSE: u32 = 104;
const TOGGLE_MUTE: u32 = 105;
const TOPMOST: u32 = 106;

pub(super) fn choose(
    hwnd: HWND,
    anchor: PhysPoint,
    locked: bool,
    interactive: bool,
    is_muted: bool,
    always_on_top: bool,
) -> Result<Option<WidgetAction>> {
    let menu = build(locked, interactive, is_muted, always_on_top)?;
    // SAFETY: The live HWND and menu belong to this UI thread. TrackPopupMenuEx receives
    // no borrowed structures; it does not require explicit activation of the Pin window.
    let id = unsafe {
        let flags = TPM_NOANIMATION | TPM_NONOTIFY | TPM_RETURNCMD | TPM_RIGHTBUTTON;
        let result = TrackPopupMenuEx(menu.as_raw(), flags.0, anchor.x, anchor.y, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        result.0 as u32
    };
    Ok(action_for_command(id))
}

pub(crate) fn build(
    locked: bool,
    interactive: bool,
    is_muted: bool,
    always_on_top: bool,
) -> Result<OwnedMenu> {
    let s = crate::system::locale::strings();
    let menu = OwnedMenu::popup()?;
    let interactive_label = if interactive {
        s.web_exit_interactive
    } else {
        s.web_enter_interactive
    };
    menu.item(INTERACTIVE, interactive_label, MF_ENABLED)?;
    menu.item(
        TOPMOST,
        s.window_always_on_top,
        if always_on_top {
            MF_CHECKED
        } else {
            MF_ENABLED
        },
    )?;
    menu.item(TOGGLE_MUTE, audio_label(s, is_muted), MF_ENABLED)?;
    menu.item(RELOAD, s.reload, MF_ENABLED)?;
    menu.item(BACK, s.web_back, MF_ENABLED)?;
    menu.separator()?;
    menu.item(
        RESET_SCALE,
        s.web_reset_scale,
        if locked { MF_GRAYED } else { MF_ENABLED },
    )?;
    menu.item(CLOSE, s.close, MF_ENABLED)?;
    Ok(menu)
}

fn audio_label(s: &I18nStrings, is_muted: bool) -> &'static str {
    if is_muted {
        s.web_enable_audio
    } else {
        s.web_mute_audio
    }
}

fn action_for_command(id: u32) -> Option<WidgetAction> {
    match id {
        INTERACTIVE => Some(WidgetAction::Web(WebWidgetAction::ToggleInteractive)),
        TOPMOST => Some(WidgetAction::ToggleAlwaysOnTop),
        TOGGLE_MUTE => Some(WidgetAction::Web(WebWidgetAction::ToggleMute)),
        RELOAD => Some(WidgetAction::Web(WebWidgetAction::Reload)),
        BACK => Some(WidgetAction::Web(WebWidgetAction::Back)),
        RESET_SCALE => Some(WidgetAction::ResetScale),
        CLOSE => Some(WidgetAction::Close),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pinlet_core::i18n::AppLanguage;

    #[test]
    fn web_menu_maps_all_seven_actions_and_ignores_dismissal() {
        assert_eq!(
            action_for_command(INTERACTIVE),
            Some(WidgetAction::Web(WebWidgetAction::ToggleInteractive))
        );
        assert_eq!(
            action_for_command(TOPMOST),
            Some(WidgetAction::ToggleAlwaysOnTop)
        );
        assert_eq!(
            action_for_command(TOGGLE_MUTE),
            Some(WidgetAction::Web(WebWidgetAction::ToggleMute))
        );
        assert_eq!(
            action_for_command(RELOAD),
            Some(WidgetAction::Web(WebWidgetAction::Reload))
        );
        assert_eq!(
            action_for_command(BACK),
            Some(WidgetAction::Web(WebWidgetAction::Back))
        );
        assert_eq!(
            action_for_command(RESET_SCALE),
            Some(WidgetAction::ResetScale)
        );
        assert_eq!(action_for_command(CLOSE), Some(WidgetAction::Close));
        assert_eq!(action_for_command(0), None);
    }

    #[test]
    fn web_menu_checks_topmost_item_according_to_state() {
        use windows::Win32::UI::WindowsAndMessaging::{GetMenuState, MF_BYCOMMAND};

        let checked_menu = build(false, false, false, true).expect("checked menu builds");
        // SAFETY: Queries native state of our live popup HMENU on this thread.
        let checked_state = unsafe { GetMenuState(checked_menu.as_raw(), TOPMOST, MF_BYCOMMAND) };
        assert_ne!(checked_state & MF_CHECKED.0, 0);

        let unchecked_menu = build(false, false, false, false).expect("unchecked menu builds");
        // SAFETY: Queries native state of our live popup HMENU on this thread.
        let unchecked_state =
            unsafe { GetMenuState(unchecked_menu.as_raw(), TOPMOST, MF_BYCOMMAND) };
        assert_eq!(unchecked_state & MF_CHECKED.0, 0);
    }

    #[test]
    fn audio_menu_label_reflects_mute_state() {
        let zh = AppLanguage::ZhCn.resolve(None).strings();
        assert_eq!(audio_label(zh, true), "启用声音");
        assert_eq!(audio_label(zh, false), "静音");

        let en = AppLanguage::EnUs.resolve(None).strings();
        assert_eq!(audio_label(en, true), "Enable sound");
        assert_eq!(audio_label(en, false), "Mute");
    }
}
