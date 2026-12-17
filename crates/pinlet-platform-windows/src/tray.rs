use std::{
    collections::HashSet,
    mem::size_of,
    sync::Arc,
    time::{Duration, Instant},
};

use pinlet_core::{controller::TrayCommand, geometry::PhysPoint, widget::WidgetId};
use pinlet_platform::{AppEvent, EventSink, ToastKind, TrayMenuModel, TrayService};
use windows::{
    core::{Result, PCWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::GetDoubleClickTime,
            Shell::{
                Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP,
                NIIF_ERROR, NIIF_INFO, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NIM_SETVERSION, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
                NOTIFY_ICON_MESSAGE,
            },
            WindowsAndMessaging::{
                LoadImageW, HICON, IMAGE_FLAGS, IMAGE_ICON, WM_CONTEXTMENU, WM_LBUTTONDBLCLK,
                WM_LBUTTONUP, WM_MBUTTONUP,
            },
        },
    },
};

use crate::{
    hotkey::WidgetShortcuts,
    runtime::{
        dpi::{small_icon_size, window_dpi},
        hidden_window::WM_APP_TRAY,
    },
    win_util::{
        lparam::{get_x_lparam, get_y_lparam, hiword, loword},
        raii::OwnedIcon,
    },
};

mod menu;

const TRAY_ID: u16 = 1;
const TRAY_ICON_RESOURCE: usize = 102;
// The SDK defines NIN_KEYSELECT as NIN_SELECT | NINF_KEY.
const KEY_SELECT: u32 = NIN_SELECT | 1;

pub(crate) struct WindowsTray {
    callback: HWND,
    menu_owner: HWND,
    sink: Arc<dyn EventSink>,
    model: Option<TrayMenuModel>,
    dormant: HashSet<WidgetId>,
    web: HashSet<WidgetId>,
    interactive: Option<WidgetId>,
    icon: Option<OwnedIcon>,
    last_activation: Option<Instant>,
    shown_toasts: HashSet<(u32, String)>,
}

impl WindowsTray {
    pub(crate) fn new(callback: HWND, menu_owner: HWND, sink: Arc<dyn EventSink>) -> Self {
        Self {
            callback,
            menu_owner,
            sink,
            model: None,
            dormant: HashSet::new(),
            web: HashSet::new(),
            interactive: None,
            icon: None,
            last_activation: None,
            shown_toasts: HashSet::new(),
        }
    }

    /// Returns whether to toggle Settings for this activation.
    pub(crate) fn handle_callback(
        &mut self,
        wparam: WPARAM,
        lparam: LPARAM,
        shortcuts: WidgetShortcuts,
    ) -> bool {
        if self.icon.is_none() {
            return false;
        }
        match decode_callback(wparam, lparam) {
            Some(TrayInput::Activate) => {
                // SAFETY: This reads a system preference without access to caller memory.
                let interval = Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }));
                accept_activation(&mut self.last_activation, Instant::now(), interval)
            }
            Some(TrayInput::Menu(anchor)) => {
                if let Some(model) = &self.model {
                    match menu::choose(
                        self.menu_owner,
                        anchor,
                        model,
                        shortcuts,
                        &self.dormant,
                        &self.web,
                        self.interactive,
                    ) {
                        Ok(Some(command)) => self.sink.send(AppEvent::Tray(command)),
                        Ok(None) => {}
                        Err(error) => eprintln!("Pinlet could not open the tray menu: {error}"),
                    }
                }
                false
            }
            Some(TrayInput::Pin) => {
                self.sink.send(AppEvent::Tray(TrayCommand::PinRegion));
                false
            }
            None => false,
        }
    }

    pub(crate) fn taskbar_created(&mut self) -> std::result::Result<(), String> {
        if self.model.is_some() {
            self.delete_icon();
            self.add_icon()?;
        }
        Ok(())
    }

    pub(crate) fn remove_notification(callback: HWND) {
        notify(NIM_DELETE, &notification_data(callback));
    }

    fn add_icon(&mut self) -> std::result::Result<(), String> {
        let icon = load_tray_icon(self.menu_owner).map_err(|error| error.to_string())?;
        let mut data = self.data();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = WM_APP_TRAY;
        data.hIcon = icon.as_raw();
        write_tray_text(&mut data.szTip, "Pinlet");
        if !notify(NIM_ADD, &data) {
            return Err("Shell_NotifyIconW(NIM_ADD) returned false".into());
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        if !notify(NIM_SETVERSION, &data) {
            notify(NIM_DELETE, &data);
            return Err("Shell_NotifyIconW(NIM_SETVERSION) returned false".into());
        }
        self.icon = Some(icon);
        Ok(())
    }

    fn delete_icon(&mut self) {
        if let Some(_icon) = self.icon.take() {
            notify(NIM_DELETE, &self.data());
        }
        self.last_activation = None;
    }

    fn data(&self) -> NOTIFYICONDATAW {
        notification_data(self.callback)
    }
}

fn notification_data(callback: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: callback,
        uID: u32::from(TRAY_ID),
        ..Default::default()
    }
}

impl TrayService for WindowsTray {
    fn set_web_modes(&mut self, widgets: HashSet<WidgetId>, interactive: Option<WidgetId>) {
        self.web = widgets;
        self.interactive = interactive;
    }

    fn set_dormant_web_widgets(&mut self, ids: HashSet<WidgetId>) {
        self.dormant = ids;
    }

    fn install(&mut self, model: &TrayMenuModel) -> std::result::Result<(), String> {
        self.model = Some(model.clone());
        if self.icon.is_none() {
            self.add_icon()?;
        }
        Ok(())
    }

    fn update(&mut self, model: &TrayMenuModel) {
        self.model = Some(model.clone());
    }

    fn toast(&mut self, kind: ToastKind, text: &str) {
        if self.icon.is_none() || text.is_empty() {
            return;
        }
        let flags = match kind {
            ToastKind::Info => NIIF_INFO,
            ToastKind::Warn => NIIF_WARNING,
            ToastKind::Error => NIIF_ERROR,
        };
        let key = (flags.0, toast_cause(text).to_owned());
        if self.shown_toasts.contains(&key) {
            return;
        }
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = flags;
        write_tray_text(&mut data.szInfoTitle, "Pinlet");
        write_tray_text(&mut data.szInfo, text);
        if data.szInfo[0] != 0 && notify(NIM_MODIFY, &data) {
            self.shown_toasts.insert(key);
        }
    }

    fn remove(&mut self) {
        self.model = None;
        self.delete_icon();
    }
}

impl Drop for WindowsTray {
    fn drop(&mut self) {
        self.remove();
    }
}

fn load_tray_icon(menu_owner: HWND) -> Result<OwnedIcon> {
    // SAFETY: A null name borrows the process executable module without increasing its refcount.
    let module = unsafe { GetModuleHandleW(PCWSTR::null()) }?;
    let dpi = window_dpi(menu_owner).unwrap_or(96);
    let (width, height) = small_icon_size(dpi)?;
    // SAFETY: The module contains integer icon resource 102. Without LR_SHARED the HICON is owned.
    let icon = unsafe {
        LoadImageW(
            Some(HINSTANCE(module.0)),
            PCWSTR(TRAY_ICON_RESOURCE as *const u16),
            IMAGE_ICON,
            width,
            height,
            IMAGE_FLAGS(0),
        )
    }?;
    // SAFETY: LoadImageW used IMAGE_ICON without LR_SHARED, transferring icon ownership.
    Ok(unsafe { OwnedIcon::from_raw(HICON(icon.0)) })
}

fn notify(operation: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> bool {
    // SAFETY: The sized structure and any referenced icon remain live during this synchronous call.
    unsafe { Shell_NotifyIconW(operation, data) }.as_bool()
}

#[derive(Debug, PartialEq, Eq)]
enum TrayInput {
    Activate,
    Menu(PhysPoint),
    Pin,
}

fn decode_callback(wparam: WPARAM, lparam: LPARAM) -> Option<TrayInput> {
    let packed = lparam.0 as usize;
    if hiword(packed) != TRAY_ID {
        return None;
    }
    match u32::from(loword(packed)) {
        NIN_SELECT | KEY_SELECT | WM_LBUTTONUP | WM_LBUTTONDBLCLK => Some(TrayInput::Activate),
        WM_CONTEXTMENU => {
            let point = LPARAM(wparam.0 as isize);
            Some(TrayInput::Menu(PhysPoint {
                x: get_x_lparam(point),
                y: get_y_lparam(point),
            }))
        }
        WM_MBUTTONUP => Some(TrayInput::Pin),
        _ => None,
    }
}

fn accept_activation(last: &mut Option<Instant>, now: Instant, interval: Duration) -> bool {
    // A gesture can produce both NIN_SELECT and raw button events. Treat the sequence as one toggle.
    if last.is_some_and(|previous| now.saturating_duration_since(previous) <= interval) {
        return false;
    }
    *last = Some(now);
    true
}

fn write_tray_text(buffer: &mut [u16], text: &str) {
    let mut offset = 0;
    buffer.fill(0);
    for ch in text.chars().take_while(|&ch| ch != '\0') {
        let mut utf16 = [0; 2];
        let units = ch.encode_utf16(&mut utf16);
        let end = offset + units.len();
        if end >= buffer.len() {
            break;
        }
        buffer[offset..end].copy_from_slice(units);
        offset = end;
    }
}

fn toast_cause(text: &str) -> &str {
    if text.starts_with("Saved to ") {
        "Export saved"
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn callback(event: u32, id: u16) -> LPARAM {
        LPARAM(((u32::from(id) << 16) | event) as isize)
    }

    #[test]
    fn decodes_v4_signed_menu_position() {
        let anchor =
            WPARAM((u32::from(-900_i16 as u16) << 16 | u32::from(-2560_i16 as u16)) as usize);
        assert_eq!(
            decode_callback(anchor, callback(WM_CONTEXTMENU, TRAY_ID)),
            Some(TrayInput::Menu(PhysPoint { x: -2560, y: -900 })),
        );
    }

    #[test]
    fn dispatches_activation_and_middle_click_for_our_u_id() {
        for message in [WM_LBUTTONUP, WM_LBUTTONDBLCLK, NIN_SELECT, KEY_SELECT] {
            assert_eq!(
                decode_callback(WPARAM(0), callback(message, TRAY_ID)),
                Some(TrayInput::Activate),
            );
        }
        assert_eq!(
            decode_callback(WPARAM(0), callback(WM_MBUTTONUP, TRAY_ID)),
            Some(TrayInput::Pin),
        );
        assert_eq!(decode_callback(WPARAM(0), callback(WM_LBUTTONUP, 2)), None,);
        assert_eq!(decode_callback(WPARAM(0), callback(0, TRAY_ID)), None);
    }

    #[test]
    fn one_toggle_per_double_click_or_duplicate_shell_activation() {
        let mut last = None;
        let first = Instant::now();
        let interval = Duration::from_millis(500);
        assert!(accept_activation(&mut last, first, interval));
        assert!(!accept_activation(&mut last, first, interval));
        assert!(!accept_activation(&mut last, first + interval, interval));
        assert!(accept_activation(
            &mut last,
            first + interval + Duration::from_millis(1),
            interval,
        ));
    }

    #[test]
    fn tray_text_reserves_nul_and_keeps_surrogate_pairs_whole() {
        let mut small = [9; 3];
        write_tray_text(&mut small, "A🪟");
        assert_eq!(small, [65, 0, 0]);
        write_tray_text(&mut small, "🪟\0B");
        assert_eq!(small, [0xd83e, 0xde9f, 0]);
        assert_eq!(toast_cause("Saved to a.png"), toast_cause("Saved to b.png"));
        assert_ne!(
            toast_cause("Saved to a.png"),
            toast_cause("Selection coming in M3")
        );
    }

    #[test]
    fn win32_loads_new_app_and_tray_ico_files_across_sizes() {
        use crate::win_util::wstr::to_wide_nul;
        use std::path::Path;
        use windows::Win32::UI::WindowsAndMessaging::LR_LOADFROMFILE;

        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root");

        for (rel, sizes) in [
            ("assets/icons/app.ico", &[16, 24, 32, 48, 64, 256][..]),
            ("assets/icons/tray.ico", &[16, 20, 24, 32, 48][..]),
        ] {
            let wide = to_wide_nul(root.join(rel)).expect("wide icon path");
            for &size in sizes {
                // SAFETY: LR_LOADFROMFILE loads an owned HICON from the NUL-terminated file path;
                // OwnedIcon immediately takes ownership and releases it via DestroyIcon on drop.
                let handle = unsafe {
                    LoadImageW(
                        None,
                        PCWSTR(wide.as_ptr()),
                        IMAGE_ICON,
                        size,
                        size,
                        LR_LOADFROMFILE,
                    )
                }
                .unwrap_or_else(|e| panic!("LoadImageW failed for {rel} at {size}x{size}: {e}"));
                // SAFETY: LoadImageW returned a non-shared HICON whose ownership transfers here.
                let icon = unsafe { OwnedIcon::from_raw(HICON(handle.0)) };
                assert!(!icon.as_raw().is_invalid());
            }
        }
    }
}
