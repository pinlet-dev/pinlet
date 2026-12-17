use std::collections::HashSet;

use pinlet_core::{controller::TrayCommand, geometry::PhysPoint, widget::WidgetId};
use pinlet_platform::TrayMenuModel;
use windows::{
    core::Result,
    Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{MF_ENABLED, TPM_BOTTOMALIGN},
    },
};

use crate::{hotkey::WidgetShortcuts, win_util::raii::OwnedMenu};

const CAPTURE_REGION: u32 = 0x1000;
const REALTIME_CAPTURE: u32 = 0x1001;
const RECORD_REGION: u32 = 0x1002;
const RECORD_FULLSCREEN: u32 = 0x1003;
const SETTINGS: u32 = 0x1004;
const QUIT: u32 = 0x1005;

pub(super) fn choose(
    owner: HWND,
    anchor: PhysPoint,
    model: &TrayMenuModel,
    _shortcuts: WidgetShortcuts,
    _dormant: &HashSet<WidgetId>,
    _web: &HashSet<WidgetId>,
    _interactive: Option<WidgetId>,
) -> Result<Option<TrayCommand>> {
    let menu = build_menu(model)?;
    let command = menu.choose(owner, anchor, TPM_BOTTOMALIGN);
    Ok(command_for_id(command))
}

fn build_menu(model: &TrayMenuModel) -> Result<OwnedMenu> {
    let s = crate::system::locale::strings();
    let menu = OwnedMenu::popup()?;
    let capture_label = format!(
        "{} ({})",
        s.tray_capture_region, model.begin_selection_hotkey_label
    );
    menu.item(CAPTURE_REGION, &capture_label, MF_ENABLED)?;

    let realtime_label = match &model.pin_web_region_hotkey_label {
        Some(hk) => format!("{} ({hk})", s.tray_realtime_capture),
        None => s.tray_realtime_capture.to_owned(),
    };
    menu.item(REALTIME_CAPTURE, &realtime_label, MF_ENABLED)?;

    menu.item(RECORD_REGION, s.tray_record_region, MF_ENABLED)?;
    menu.item(RECORD_FULLSCREEN, s.tray_record_fullscreen, MF_ENABLED)?;
    menu.separator()?;
    menu.item(SETTINGS, s.settings_menu, MF_ENABLED)?;
    menu.item(QUIT, s.quit, MF_ENABLED)?;
    Ok(menu)
}

fn command_for_id(command: u32) -> Option<TrayCommand> {
    Some(match command {
        CAPTURE_REGION => TrayCommand::PinRegion,
        REALTIME_CAPTURE => TrayCommand::PinWebRegion,
        RECORD_REGION => TrayCommand::RecordRegion,
        RECORD_FULLSCREEN => TrayCommand::RecordFullScreen,
        SETTINGS => TrayCommand::OpenSettings,
        QUIT => TrayCommand::Quit,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_menu_maps_all_six_minimal_v22_actions() {
        assert_eq!(command_for_id(0), None);
        assert_eq!(command_for_id(CAPTURE_REGION), Some(TrayCommand::PinRegion));
        assert_eq!(
            command_for_id(REALTIME_CAPTURE),
            Some(TrayCommand::PinWebRegion)
        );
        assert_eq!(
            command_for_id(RECORD_REGION),
            Some(TrayCommand::RecordRegion)
        );
        assert_eq!(
            command_for_id(RECORD_FULLSCREEN),
            Some(TrayCommand::RecordFullScreen)
        );
        assert_eq!(command_for_id(SETTINGS), Some(TrayCommand::OpenSettings));
        assert_eq!(command_for_id(QUIT), Some(TrayCommand::Quit));
    }
}
