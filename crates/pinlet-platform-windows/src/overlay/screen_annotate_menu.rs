//! Right-click Win32 context menu for the static screen magnify & annotate overlay.

use pinlet_core::{
    geometry::PhysPoint,
    screen_annotate::{AnnotateColor, AnnotationTool, StrokeWidth},
};
use windows::{
    core::Result,
    Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            SetForegroundWindow, MENU_ITEM_FLAGS, MF_CHECKED, MF_ENABLED, MF_GRAYED,
            TPM_NOANIMATION, TPM_NONOTIFY,
        },
    },
};

use crate::win_util::raii::OwnedMenu;

const COLOR_BASE: u32 = 100;
const WIDTH_BASE: u32 = 200;
const TOOL_BASE: u32 = 300;
const UNDO: u32 = 1;
const CLEAR: u32 = 2;
const COPY: u32 = 3;
const SAVE: u32 = 4;
const PIN: u32 = 5;
const EXIT: u32 = 6;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum AnnotateMenuAction {
    Tool(AnnotationTool),
    Color(AnnotateColor),
    Width(StrokeWidth),
    Undo,
    Clear,
    Copy,
    Save,
    Pin,
    Exit,
}

#[derive(Copy, Clone, Debug)]
pub(super) struct AnnotateMenuState {
    pub tool: AnnotationTool,
    pub color: AnnotateColor,
    pub width: StrokeWidth,
    pub can_undo: bool,
    pub has_items: bool,
}

pub(super) fn choose(
    hwnd: HWND,
    anchor: PhysPoint,
    state: &AnnotateMenuState,
) -> Result<Option<AnnotateMenuAction>> {
    let menu = build(state)?;
    let id = menu.choose(hwnd, anchor, TPM_NONOTIFY | TPM_NOANIMATION);
    // SAFETY: Keeps keyboard focus on our live overlay window after dismissing the popup menu.
    let _ = unsafe { SetForegroundWindow(hwnd) };
    Ok(action_for_command(id))
}

pub(crate) fn build(state: &AnnotateMenuState) -> Result<OwnedMenu> {
    let s = crate::system::locale::strings();
    let menu = OwnedMenu::popup()?;

    for (index, tool) in AnnotationTool::ALL.into_iter().enumerate() {
        menu.item(
            TOOL_BASE + index as u32,
            tool_label(tool),
            checked(state.tool == tool),
        )?;
    }
    menu.separator()?;

    let colors = OwnedMenu::popup()?;
    for (index, color) in AnnotateColor::ALL.into_iter().enumerate() {
        let label = color_label(color);
        colors.item(
            COLOR_BASE + index as u32,
            label,
            checked(state.color == color),
        )?;
    }
    menu.submenu(s.annotate_color, colors)?;

    let widths = OwnedMenu::popup()?;
    for (index, width) in StrokeWidth::ALL.into_iter().enumerate() {
        let label = width_label(width);
        widths.item(
            WIDTH_BASE + index as u32,
            label,
            checked(state.width == width),
        )?;
    }
    menu.submenu(s.annotate_width, widths)?;

    menu.item(
        UNDO,
        s.annotate_undo,
        if state.can_undo {
            MF_ENABLED
        } else {
            MF_GRAYED
        },
    )?;
    menu.item(
        CLEAR,
        s.annotate_clear,
        if state.has_items {
            MF_ENABLED
        } else {
            MF_GRAYED
        },
    )?;
    menu.separator()?;
    menu.item(COPY, s.annotate_copy, MF_ENABLED)?;
    menu.item(SAVE, s.annotate_save, MF_ENABLED)?;
    menu.item(PIN, s.annotate_pin, MF_ENABLED)?;
    menu.item(EXIT, s.annotate_exit, MF_ENABLED)?;
    Ok(menu)
}

fn tool_label(tool: AnnotationTool) -> &'static str {
    let s = crate::system::locale::strings();
    match tool {
        AnnotationTool::Move => s.annotate_tool_move,
        AnnotationTool::Brush => s.annotate_tool_brush,
        AnnotationTool::Arrow => s.annotate_tool_arrow,
        AnnotationTool::Rect => s.annotate_tool_rect,
        AnnotationTool::Mosaic => s.annotate_tool_mosaic,
        AnnotationTool::Text => s.annotate_tool_text,
        AnnotationTool::Eraser => s.annotate_tool_eraser,
        AnnotationTool::ColorPicker => s.annotate_tool_color_picker,
    }
}

fn color_label(color: AnnotateColor) -> &'static str {
    let s = crate::system::locale::strings();
    match color {
        AnnotateColor::Red => s.annotate_color_red,
        AnnotateColor::Orange => s.annotate_color_orange,
        AnnotateColor::Yellow => s.annotate_color_yellow,
        AnnotateColor::Green => s.annotate_color_green,
        AnnotateColor::Cyan => s.annotate_color_cyan,
        AnnotateColor::Blue => s.annotate_color_blue,
        AnnotateColor::Purple => s.annotate_color_purple,
        AnnotateColor::Black => s.annotate_color_black,
        AnnotateColor::White => s.annotate_color_white,
    }
}

fn width_label(width: StrokeWidth) -> &'static str {
    let s = crate::system::locale::strings();
    match width {
        StrokeWidth::Thin => s.annotate_width_thin,
        StrokeWidth::Medium => s.annotate_width_medium,
        StrokeWidth::Thick => s.annotate_width_thick,
    }
}

fn checked(value: bool) -> MENU_ITEM_FLAGS {
    if value {
        MF_CHECKED
    } else {
        MF_ENABLED
    }
}

pub(super) fn action_for_command(id: u32) -> Option<AnnotateMenuAction> {
    match id {
        UNDO => Some(AnnotateMenuAction::Undo),
        CLEAR => Some(AnnotateMenuAction::Clear),
        COPY => Some(AnnotateMenuAction::Copy),
        SAVE => Some(AnnotateMenuAction::Save),
        PIN => Some(AnnotateMenuAction::Pin),
        EXIT => Some(AnnotateMenuAction::Exit),
        id if id >= TOOL_BASE => AnnotationTool::ALL
            .get((id - TOOL_BASE) as usize)
            .copied()
            .map(AnnotateMenuAction::Tool),
        id if id >= WIDTH_BASE => StrokeWidth::ALL
            .get((id - WIDTH_BASE) as usize)
            .copied()
            .map(AnnotateMenuAction::Width),
        id if id >= COLOR_BASE => AnnotateColor::ALL
            .get((id - COLOR_BASE) as usize)
            .copied()
            .map(AnnotateMenuAction::Color),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::{GetMenuState, GetSubMenu, MF_BYCOMMAND};

    use super::*;

    #[test]
    fn maps_all_tools_colors_widths_actions_and_dismissal() {
        for (idx, tool) in AnnotationTool::ALL.into_iter().enumerate() {
            assert_eq!(
                action_for_command(TOOL_BASE + idx as u32),
                Some(AnnotateMenuAction::Tool(tool))
            );
        }
        for (idx, color) in AnnotateColor::ALL.into_iter().enumerate() {
            assert_eq!(
                action_for_command(COLOR_BASE + idx as u32),
                Some(AnnotateMenuAction::Color(color))
            );
        }
        for (idx, width) in StrokeWidth::ALL.into_iter().enumerate() {
            assert_eq!(
                action_for_command(WIDTH_BASE + idx as u32),
                Some(AnnotateMenuAction::Width(width))
            );
        }
        assert_eq!(action_for_command(UNDO), Some(AnnotateMenuAction::Undo));
        assert_eq!(action_for_command(CLEAR), Some(AnnotateMenuAction::Clear));
        assert_eq!(action_for_command(COPY), Some(AnnotateMenuAction::Copy));
        assert_eq!(action_for_command(SAVE), Some(AnnotateMenuAction::Save));
        assert_eq!(action_for_command(PIN), Some(AnnotateMenuAction::Pin));
        assert_eq!(action_for_command(EXIT), Some(AnnotateMenuAction::Exit));
        assert_eq!(action_for_command(0), None);
        assert_eq!(action_for_command(TOOL_BASE + 99), None);
        assert_eq!(action_for_command(COLOR_BASE + 99), None);
        assert_eq!(action_for_command(WIDTH_BASE + 99), None);
    }

    #[test]
    fn native_menu_checks_selected_tool_color_and_width_and_grays_empty_undo() {
        let menu = build(&AnnotateMenuState {
            tool: AnnotationTool::Text,
            color: AnnotateColor::Blue,
            width: StrokeWidth::Thick,
            can_undo: false,
            has_items: false,
        })
        .expect("annotate menu builds");
        // SAFETY: Queries read-only menu state from our live popup HMENU on this thread.
        unsafe {
            let move_state = GetMenuState(menu.as_raw(), TOOL_BASE, MF_BYCOMMAND);
            let brush_state = GetMenuState(menu.as_raw(), TOOL_BASE + 1, MF_BYCOMMAND);
            let mosaic_state = GetMenuState(menu.as_raw(), TOOL_BASE + 4, MF_BYCOMMAND);
            let text_state = GetMenuState(menu.as_raw(), TOOL_BASE + 5, MF_BYCOMMAND);
            let eraser_state = GetMenuState(menu.as_raw(), TOOL_BASE + 6, MF_BYCOMMAND);
            let picker_state = GetMenuState(menu.as_raw(), TOOL_BASE + 7, MF_BYCOMMAND);
            let color_sub = GetSubMenu(menu.as_raw(), 9);
            let width_sub = GetSubMenu(menu.as_raw(), 10);
            let blue_state = GetMenuState(color_sub, COLOR_BASE + 5, MF_BYCOMMAND);
            let red_state = GetMenuState(color_sub, COLOR_BASE, MF_BYCOMMAND);
            let thick_state = GetMenuState(width_sub, WIDTH_BASE + 2, MF_BYCOMMAND);
            let undo_state = GetMenuState(menu.as_raw(), UNDO, MF_BYCOMMAND);
            assert_eq!(move_state & MF_CHECKED.0, 0);
            assert_eq!(brush_state & MF_CHECKED.0, 0);
            assert_eq!(mosaic_state & MF_CHECKED.0, 0);
            assert_ne!(text_state & MF_CHECKED.0, 0);
            assert_eq!(eraser_state & MF_CHECKED.0, 0);
            assert_eq!(picker_state & MF_CHECKED.0, 0);
            assert_ne!(blue_state & MF_CHECKED.0, 0);
            assert_eq!(red_state & MF_CHECKED.0, 0);
            assert_ne!(thick_state & MF_CHECKED.0, 0);
            assert_ne!(undo_state & MF_GRAYED.0, 0);
        }
    }

    #[test]
    fn native_menu_places_color_picker_after_eraser_and_checks_when_selected() {
        assert_eq!(AnnotationTool::ALL[6], AnnotationTool::Eraser);
        assert_eq!(AnnotationTool::ALL[7], AnnotationTool::ColorPicker);
        let menu = build(&AnnotateMenuState {
            tool: AnnotationTool::ColorPicker,
            color: AnnotateColor::Red,
            width: StrokeWidth::Medium,
            can_undo: false,
            has_items: false,
        })
        .expect("annotate menu builds");
        // SAFETY: Queries read-only menu state from our live popup HMENU on this thread.
        unsafe {
            let brush_state = GetMenuState(menu.as_raw(), TOOL_BASE + 1, MF_BYCOMMAND);
            let eraser_state = GetMenuState(menu.as_raw(), TOOL_BASE + 6, MF_BYCOMMAND);
            let picker_state = GetMenuState(menu.as_raw(), TOOL_BASE + 7, MF_BYCOMMAND);
            assert_eq!(brush_state & MF_CHECKED.0, 0);
            assert_eq!(eraser_state & MF_CHECKED.0, 0);
            assert_ne!(picker_state & MF_CHECKED.0, 0);
        }
    }

    #[test]
    fn native_menu_places_move_tool_first_and_checks_when_selected() {
        assert_eq!(AnnotationTool::ALL[0], AnnotationTool::Move);
        let menu = build(&AnnotateMenuState {
            tool: AnnotationTool::Move,
            color: AnnotateColor::Red,
            width: StrokeWidth::Medium,
            can_undo: true,
            has_items: true,
        })
        .expect("annotate menu builds");
        // SAFETY: Queries read-only menu state from our live popup HMENU on this thread.
        unsafe {
            let move_state = GetMenuState(menu.as_raw(), TOOL_BASE, MF_BYCOMMAND);
            let brush_state = GetMenuState(menu.as_raw(), TOOL_BASE + 1, MF_BYCOMMAND);
            assert_ne!(move_state & MF_CHECKED.0, 0);
            assert_eq!(brush_state & MF_CHECKED.0, 0);
        }
    }
}
