use pinlet_core::{
    controller::WidgetAction,
    geometry::PhysPoint,
    hotkey::HotkeySpec,
    widget::{Interaction, Opacity},
};
use windows::{
    core::Result,
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::DwmFlush,
        UI::WindowsAndMessaging::{
            GetForegroundWindow, SetForegroundWindow, MENU_ITEM_FLAGS, MF_CHECKED, MF_ENABLED,
            MF_GRAYED, TPM_NOANIMATION, TPM_NONOTIFY,
        },
    },
};

use crate::win_util::raii::OwnedMenu;

const PAUSE: u32 = 1;
const REFRESH: u32 = 2;
const MODE: u32 = 3;
const TOPMOST: u32 = 4;
const LOCK: u32 = 5;
const CLICK_THROUGH: u32 = 6;
const RESET_SIZE: u32 = 7;
const COPY: u32 = 8;
const SAVE: u32 = 9;
const CLOSE: u32 = 10;
const TOGGLE_SOURCE_CLOAK: u32 = 11;
const OPACITY_BASE: u32 = 20;
const OPACITIES: [u8; 5] = [20, 40, 60, 80, 100];

pub(crate) struct MenuState {
    pub(crate) live: bool,
    pub(crate) paused: bool,
    pub(crate) always_on_top: bool,
    pub(crate) opacity: Opacity,
    pub(crate) interaction: Interaction,
    pub(crate) window_monitor: bool,
    pub(crate) source_cloaked: bool,
    pub(crate) monitor_frozen: bool,
}

pub(super) fn choose(
    hwnd: HWND,
    anchor: PhysPoint,
    state: MenuState,
    shortcut: Option<HotkeySpec>,
) -> Result<Option<WidgetAction>> {
    let menu = build(&state, shortcut)?;
    // SAFETY: These calls read the foreground HWND supplied by the window manager.
    let previous = unsafe { GetForegroundWindow() };
    let id = menu.choose(hwnd, anchor, TPM_NONOTIFY | TPM_NOANIMATION);
    // SAFETY: User32 validates both HWNDs. Restore only when the widget still owns focus.
    unsafe {
        if !previous.is_invalid() && previous != hwnd && GetForegroundWindow() == hwnd {
            let _ = SetForegroundWindow(previous);
        }
    }
    // SAFETY: Synchronizes the popup's removal and focus change before capture resumes.
    if let Err(error) = unsafe { DwmFlush() } {
        eprintln!("Pinlet could not synchronize the dismissed widget menu: {error}");
    }
    Ok(action_for_command(id, state.interaction))
}

pub(crate) fn build(state: &MenuState, shortcut: Option<HotkeySpec>) -> Result<OwnedMenu> {
    let s = crate::system::locale::strings();
    let menu = OwnedMenu::popup()?;
    if state.window_monitor {
        let cloak_label = if state.source_cloaked {
            s.monitor_restore_source
        } else {
            s.monitor_hide_source
        };
        let cloak_flag = if state.monitor_frozen {
            MF_GRAYED
        } else {
            MF_ENABLED
        };
        menu.item(TOGGLE_SOURCE_CLOAK, cloak_label, cloak_flag)?;
        menu.item(
            TOPMOST,
            s.window_always_on_top,
            checked(state.always_on_top),
        )?;
        let locked = state.interaction == Interaction::Locked;
        menu.item(
            RESET_SIZE,
            s.web_reset_scale,
            if locked { MF_GRAYED } else { MF_ENABLED },
        )?;
        menu.separator()?;
        menu.item(CLOSE, s.close, MF_ENABLED)?;
        return Ok(menu);
    }
    if !state.live {
        menu.item(TOPMOST, s.always_on_top, checked(state.always_on_top))?;
        menu.submenu(s.opacity, build_opacity_submenu(state.opacity)?)?;
        menu.item(RESET_SIZE, s.reset_size, MF_ENABLED)?;
        menu.separator()?;
        menu.item(COPY, s.copy_clipboard, MF_ENABLED)?;
        menu.item(SAVE, s.annotate_save, MF_ENABLED)?;
        menu.item(CLOSE, s.close, MF_ENABLED)?;
        return Ok(menu);
    }
    let paused = if state.paused { s.resume } else { s.pause };
    menu.item(PAUSE, paused, MF_ENABLED)?;
    menu.item(REFRESH, s.refresh_now, MF_ENABLED)?;
    menu.item(MODE, s.switch_snapshot, MF_ENABLED)?;
    menu.separator()?;
    menu.item(TOPMOST, s.always_on_top, checked(state.always_on_top))?;
    menu.submenu(s.opacity, build_opacity_submenu(state.opacity)?)?;
    let locked = state.interaction == Interaction::Locked;
    menu.item(LOCK, s.lock_position, checked(locked))?;
    let click_through = match shortcut {
        Some(key) => format!("{} ({key})", s.click_through),
        None => s.restore_from_tray.to_owned(),
    };
    menu.item(
        CLICK_THROUGH,
        &click_through,
        checked(state.interaction == Interaction::ClickThrough),
    )?;
    menu.item(
        RESET_SIZE,
        s.reset_size,
        if locked { MF_GRAYED } else { MF_ENABLED },
    )?;
    menu.separator()?;
    menu.item(COPY, s.copy_clipboard, MF_ENABLED)?;
    menu.item(SAVE, s.save_as, MF_ENABLED)?;
    menu.item(CLOSE, s.close, MF_ENABLED)?;
    Ok(menu)
}

fn build_opacity_submenu(current: Opacity) -> Result<OwnedMenu> {
    let opacity = OwnedMenu::popup()?;
    for (index, percent) in OPACITIES.into_iter().enumerate() {
        let selected = current == Opacity::new(f32::from(percent) / 100.0);
        opacity.item(
            OPACITY_BASE + index as u32,
            &format!("{percent}%"),
            checked(selected),
        )?;
    }
    Ok(opacity)
}

fn checked(value: bool) -> MENU_ITEM_FLAGS {
    if value {
        MF_CHECKED
    } else {
        MF_ENABLED
    }
}

pub(crate) fn action_for_command(id: u32, interaction: Interaction) -> Option<WidgetAction> {
    Some(match id {
        PAUSE => WidgetAction::TogglePause,
        REFRESH => WidgetAction::RefreshNow,
        MODE => WidgetAction::ToggleMode,
        TOPMOST => WidgetAction::ToggleAlwaysOnTop,
        LOCK => WidgetAction::SetInteraction(if interaction == Interaction::Locked {
            Interaction::Normal
        } else {
            Interaction::Locked
        }),
        CLICK_THROUGH => {
            WidgetAction::SetInteraction(if interaction == Interaction::ClickThrough {
                Interaction::Normal
            } else {
                Interaction::ClickThrough
            })
        }
        RESET_SIZE => WidgetAction::ResetScale,
        COPY => WidgetAction::CopyToClipboard,
        SAVE => WidgetAction::SaveToFile,
        CLOSE => WidgetAction::Close,
        TOGGLE_SOURCE_CLOAK => WidgetAction::ToggleSourceCloak,
        id => {
            WidgetAction::SetOpacityPercent(*OPACITIES.get(id.checked_sub(OPACITY_BASE)? as usize)?)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_maps_all_presets_and_dismissal_without_emitting_a_fake_action() {
        for (index, percent) in OPACITIES.into_iter().enumerate() {
            assert_eq!(
                action_for_command(OPACITY_BASE + index as u32, Interaction::Normal),
                Some(WidgetAction::SetOpacityPercent(percent))
            );
        }
        assert_eq!(action_for_command(0, Interaction::Normal), None);
        assert_eq!(
            action_for_command(OPACITY_BASE + 5, Interaction::Normal),
            None
        );
        assert_eq!(
            action_for_command(LOCK, Interaction::Locked),
            Some(WidgetAction::SetInteraction(Interaction::Normal))
        );
        assert_eq!(
            action_for_command(CLICK_THROUGH, Interaction::Normal),
            Some(WidgetAction::SetInteraction(Interaction::ClickThrough))
        );
        assert_eq!(
            action_for_command(TOGGLE_SOURCE_CLOAK, Interaction::Normal),
            Some(WidgetAction::ToggleSourceCloak)
        );
    }

    #[test]
    fn window_monitor_menu_places_hide_restore_source_first_and_checks_topmost() {
        use windows::Win32::UI::WindowsAndMessaging::{GetMenuItemID, GetMenuState, MF_BYCOMMAND};

        let menu = build(
            &MenuState {
                live: true,
                paused: false,
                always_on_top: true,
                opacity: Opacity::default(),
                interaction: Interaction::Normal,
                window_monitor: true,
                source_cloaked: false,
                monitor_frozen: false,
            },
            None,
        )
        .expect("menu builds");
        // SAFETY: Reads the first two item IDs and state from our live popup HMENU on this thread.
        let (first_id, second_id, checked_state) = unsafe {
            (
                GetMenuItemID(menu.as_raw(), 0),
                GetMenuItemID(menu.as_raw(), 1),
                GetMenuState(menu.as_raw(), TOPMOST, MF_BYCOMMAND),
            )
        };
        assert_eq!(first_id, TOGGLE_SOURCE_CLOAK);
        assert_eq!(second_id, TOPMOST);
        assert_ne!(checked_state & MF_CHECKED.0, 0);

        let unchecked = build(
            &MenuState {
                live: true,
                paused: false,
                always_on_top: false,
                opacity: Opacity::default(),
                interaction: Interaction::Normal,
                window_monitor: true,
                source_cloaked: false,
                monitor_frozen: false,
            },
            None,
        )
        .expect("unchecked menu builds");
        // SAFETY: Queries native menu item state from our live popup HMENU on this thread.
        let unchecked_state = unsafe { GetMenuState(unchecked.as_raw(), TOPMOST, MF_BYCOMMAND) };
        assert_eq!(unchecked_state & MF_CHECKED.0, 0);
    }

    #[test]
    fn static_snapshot_menu_contains_only_six_grouped_items_and_omits_live_and_lock_items() {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetMenuItemCount, GetMenuItemID, GetMenuState, GetSubMenu, MF_BYCOMMAND,
        };

        let menu = build(
            &MenuState {
                live: false,
                paused: false,
                always_on_top: true,
                opacity: Opacity::new(0.8),
                interaction: Interaction::Normal,
                window_monitor: false,
                source_cloaked: false,
                monitor_frozen: false,
            },
            None,
        )
        .expect("static menu builds");

        // SAFETY: Queries read-only item count, IDs, submenus, and states on our live HMENU.
        unsafe {
            // 3 items (Topmost, Opacity submenu, Reset 100%) + 1 separator + 3 items (Copy, Save, Close) = 7 entries.
            assert_eq!(GetMenuItemCount(Some(menu.as_raw())), 7);
            assert_eq!(GetMenuItemID(menu.as_raw(), 0), TOPMOST);
            assert!(!GetSubMenu(menu.as_raw(), 1).is_invalid());
            assert_eq!(GetMenuItemID(menu.as_raw(), 2), RESET_SIZE);
            assert_eq!(GetMenuItemID(menu.as_raw(), 3), 0); // separator
            assert_eq!(GetMenuItemID(menu.as_raw(), 4), COPY);
            assert_eq!(GetMenuItemID(menu.as_raw(), 5), SAVE);
            assert_eq!(GetMenuItemID(menu.as_raw(), 6), CLOSE);

            assert_ne!(
                GetMenuState(menu.as_raw(), TOPMOST, MF_BYCOMMAND) & MF_CHECKED.0,
                0
            );
            let opacity_sub = GetSubMenu(menu.as_raw(), 1);
            // 80% is index 3 in [20, 40, 60, 80, 100].
            assert_ne!(
                GetMenuState(opacity_sub, OPACITY_BASE + 3, MF_BYCOMMAND) & MF_CHECKED.0,
                0
            );

            // Removed items must not exist in the static widget menu (GetMenuState returns u32::MAX).
            for removed in [PAUSE, REFRESH, MODE, LOCK, CLICK_THROUGH] {
                assert_eq!(
                    GetMenuState(menu.as_raw(), removed, MF_BYCOMMAND),
                    u32::MAX,
                    "removed command {removed} must be absent from static widget menu"
                );
            }
        }
    }
}
