use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use pinlet_core::{
    config::AppConfig,
    geometry::ScreenRect,
    hotkey::{HotkeyAction, HotkeySpec},
};
use pinlet_platform::{AppEvent, EventSink, GlobalHotkeyManager, PlatformCapabilities, UiHost};
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        UI::{
            Input::KeyboardAndMouse::{VK_F21, VK_F22},
            WindowsAndMessaging::{
                GetWindowRect, IsWindow, SendMessageW, HTCAPTION, HTCLIENT, HWND_MESSAGE,
                WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN,
                WM_LBUTTONUP, WM_NCHITTEST, WNDCLASS_STYLES,
            },
        },
    },
};

use crate::{
    gfx::GfxDevice,
    hotkey::WindowsHotkeys,
    monitors::enumerate_monitors,
    runtime::dpi::{dip_to_px, enable_per_monitor_v2, window_dpi},
    system::os_version,
    win_util::{
        raii::OwnedHwnd,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
    },
};

use super::{window, WindowsUi};

#[derive(Default)]
struct Events(Mutex<Vec<AppEvent>>);

impl EventSink for Events {
    fn send(&self, event: AppEvent) {
        self.0.lock().unwrap().push(event);
    }
}

#[test]
#[ignore = "requires the Windows desktop, DComp and native hotkey registration"]
fn native_ui_settings_messages_and_hotkey_probe() -> Result<()> {
    enable_per_monitor_v2()?;
    let build = os_version::windows_build()?;
    let desktop = enumerate_monitors().expect("monitor snapshot");
    let events = Arc::new(Events::default());
    let mut ui = WindowsUi::new(events.clone(), |message| eprintln!("{message}"));
    ui.set_capabilities(PlatformCapabilities {
        os_build: build,
        ..Default::default()
    });
    ui.open_settings(AppConfig::default(), Vec::new());
    let hwnd =
        ui.0.borrow()
            .settings
            .as_ref()
            .and_then(|window| window.hwnd())
            .unwrap();
    let device = GfxDevice::acquire()?;
    let weak = Arc::downgrade(&device);
    drop(device);
    ui.open_settings(AppConfig::default(), Vec::new());
    assert_eq!(ui.0.borrow().settings.as_ref().unwrap().hwnd(), Some(hwnd));

    let dpi = window_dpi(hwnd).unwrap();
    let px = |dip| dip_to_px(dip, dpi) as i32;
    let mut rect = RECT::default();
    // SAFETY: This settings HWND is live and the local output rectangle is writable.
    unsafe { GetWindowRect(hwnd, &mut rect) }?;
    assert_eq!(rect.right - rect.left, px(760.0));
    assert_eq!(rect.bottom - rect.top, px(540.0));
    let inactive = message_window()?;
    let mut manager = WindowsHotkeys::new(inactive.as_raw().unwrap(), events.clone());
    click(hwnd, px(500.0), px(185.0));
    ui.drain_actions(&mut manager);
    let general = std::mem::take(&mut *events.0.lock().unwrap());
    assert!(
        matches!(&general[..], [AppEvent::SettingsChanged(config)] if config.general.autostart),
        "general toggle native event: {general:?}"
    );
    assert_eq!(
        send(
            hwnd,
            WM_NCHITTEST,
            WPARAM(0),
            point(rect.left + px(40.0), rect.top + px(22.0))
        )
        .0,
        HTCAPTION as isize
    );
    assert_eq!(
        send(
            hwnd,
            WM_NCHITTEST,
            WPARAM(0),
            point(rect.right - px(22.0), rect.top + px(22.0))
        )
        .0,
        HTCLIENT as isize
    );

    let mut suggested = rect;
    suggested.right -= px(48.0);
    suggested.bottom -= px(20.0);
    // SAFETY: The test sends this pointer-bearing message synchronously on the window thread.
    unsafe {
        SendMessageW(
            hwnd,
            WM_DPICHANGED,
            Some(WPARAM(dpi as usize | (dpi as usize) << 16)),
            Some(LPARAM(&raw const suggested as isize)),
        )
    };
    assert_eq!(
        window::size(hwnd)?.w as i32,
        suggested.right - suggested.left
    );

    let first = message_window()?;
    let second = message_window()?;
    let mut reserved = WindowsHotkeys::new(first.as_raw().unwrap(), events.clone());
    let mut hotkeys = WindowsHotkeys::new(second.as_raw().unwrap(), events.clone());
    reserved
        .register(
            HotkeyAction::BeginSelection,
            "F21".parse::<HotkeySpec>().unwrap(),
        )
        .unwrap();
    click(hwnd, px(80.0), px(114.0)); // Hotkeys
    click(hwnd, px(490.0), px(136.0)); // Start selection
    send(hwnd, WM_KEYDOWN, WPARAM(usize::from(VK_F21.0)), LPARAM(0));
    ui.drain_actions(&mut hotkeys);
    assert!(events.0.lock().unwrap().is_empty());
    click(hwnd, px(490.0), px(136.0));
    send(hwnd, WM_KEYDOWN, WPARAM(usize::from(VK_F22.0)), LPARAM(0));
    ui.drain_actions(&mut hotkeys);
    let changes = std::mem::take(&mut *events.0.lock().unwrap());
    assert!(matches!(&changes[..], [AppEvent::SettingsChanged(config)]
        if config.hotkeys.begin_selection == "F22".parse::<HotkeySpec>().unwrap()));
    ui.tick(Instant::now(), &desktop);

    send(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
    ui.drain_actions(&mut hotkeys);
    assert_eq!(*events.0.lock().unwrap(), [AppEvent::SettingsClosed]);
    assert!(!ui.is_settings_open());
    // SAFETY: IsWindow safely queries whether this former HWND is still valid.
    assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
    assert!(
        weak.upgrade().is_none(),
        "settings must release the last GPU device owner"
    );
    println!("Settings HWND, caption, close hit, suggested DPI rect, F21 conflict, F22 apply, and device release passed at {dpi} DPI");
    Ok(())
}

#[test]
#[ignore = "requires a Windows desktop and native Settings rendering"]
fn native_ui_switches_language_on_the_existing_settings_window() -> Result<()> {
    use pinlet_core::i18n::AppLanguage;
    use windows::Win32::UI::{
        Input::KeyboardAndMouse::{VK_END, VK_RETURN},
        WindowsAndMessaging::GetWindowTextW,
    };

    enable_per_monitor_v2()?;
    crate::system::locale::initialize(AppLanguage::EnUs);
    let desktop = enumerate_monitors().expect("monitor snapshot");
    let events = Arc::new(Events::default());
    let mut ui = WindowsUi::new(events.clone(), |message| eprintln!("{message}"));
    ui.set_capabilities(PlatformCapabilities {
        os_build: os_version::windows_build()?,
        ..Default::default()
    });
    let mut config = AppConfig::default();
    config.general.language = AppLanguage::EnUs;
    ui.open_settings(config, Vec::new());
    let settings_handle = |ui: &WindowsUi| ui.0.borrow().settings.as_ref().unwrap().hwnd().unwrap();
    let hwnd = settings_handle(&ui);
    let title = || {
        let mut text = [0u16; 96];
        // SAFETY: The fixture owns this live HWND and GetWindowTextW writes into the provided buffer.
        let len = unsafe { GetWindowTextW(hwnd, &mut text) } as usize;
        String::from_utf16_lossy(&text[..len])
    };
    assert_eq!(title(), "Pinlet Settings");
    let dpi = window_dpi(hwnd).unwrap();
    let px = |dip| dip_to_px(dip, dpi) as i32;
    click(hwnd, px(500.0), px(386.0));
    send(hwnd, WM_KEYDOWN, WPARAM(usize::from(VK_END.0)), LPARAM(0));
    send(
        hwnd,
        WM_KEYDOWN,
        WPARAM(usize::from(VK_RETURN.0)),
        LPARAM(0),
    );
    let owner = message_window()?;
    let mut hotkeys = WindowsHotkeys::new(owner.as_raw().unwrap(), events.clone());
    ui.drain_actions(&mut hotkeys);
    assert_eq!(
        *events.0.lock().unwrap(),
        [AppEvent::SetLanguage(AppLanguage::DeDe)]
    );

    crate::system::locale::set_preference(AppLanguage::DeDe);
    ui.update_settings_widgets(Vec::new());
    ui.tick(Instant::now(), &desktop);
    assert_eq!(settings_handle(&ui), hwnd);
    assert_eq!(title(), "Pinlet-Einstellungen");
    ui.close_settings();
    Ok(())
}

#[test]
#[cfg(feature = "web")]
#[ignore = "requires a Windows desktop and native hotkey registration"]
fn native_ui_records_and_registers_web_hotkeys() -> Result<()> {
    use pinlet_core::i18n::AppLanguage;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_F23;

    enable_per_monitor_v2()?;
    crate::system::locale::initialize(AppLanguage::EnUs);
    let events = Arc::new(Events::default());
    let mut ui = WindowsUi::new(events.clone(), |message| eprintln!("{message}"));
    ui.set_capabilities(PlatformCapabilities {
        os_build: os_version::windows_build()?,
        ..Default::default()
    });
    let mut config = AppConfig::default();
    config.hotkeys.begin_web_selection = "F19".parse().unwrap();
    ui.open_settings(config.clone(), Vec::new());
    let hwnd = ui.0.borrow().settings.as_ref().unwrap().hwnd().unwrap();
    let dpi = window_dpi(hwnd).unwrap();
    let px = |dip| dip_to_px(dip, dpi) as i32;
    click(hwnd, px(80.0), px(114.0));

    let owner = message_window()?;
    let mut hotkeys = WindowsHotkeys::new(owner.as_raw().unwrap(), events.clone());
    let observer = message_window()?;
    let mut other = WindowsHotkeys::new(observer.as_raw().unwrap(), events.clone());
    let (action, y, vk, old, new) = (HotkeyAction::BeginWebSelection, 296.0, VK_F23, "F19", "F23");
    let old = old.parse().unwrap();
    let new = new.parse().unwrap();
    hotkeys.register(action, old).unwrap();
    click(hwnd, px(500.0), px(y));
    send(hwnd, WM_KEYDOWN, WPARAM(usize::from(vk.0)), LPARAM(0));
    ui.drain_actions(&mut hotkeys);
    let change = std::mem::take(&mut *events.0.lock().unwrap());
    config.hotkeys.begin_web_selection = new;
    assert_eq!(
        change,
        [AppEvent::SettingsChanged(Box::new(config.clone()))]
    );

    hotkeys.register(action, new).unwrap();
    assert_eq!(hotkeys.registered_spec(action.id()), Some(new));
    assert_eq!(other.probe(old), Ok(()));
    assert_eq!(
        other.probe(new),
        Err(pinlet_platform::HotkeyError::Conflict)
    );
    ui.close_settings();
    Ok(())
}

#[test]
#[ignore = "checks native Settings HWND capture affinity"]
fn native_capture_affinity_for_settings() -> Result<()> {
    use crate::system::capture_affinity::{read_affinity, set_excluded};
    use windows::Win32::UI::WindowsAndMessaging::{WDA_EXCLUDEFROMCAPTURE, WDA_NONE};

    enable_per_monitor_v2()?;
    let events = Arc::new(Events::default());
    let mut ui = WindowsUi::new(events.clone(), |message| eprintln!("{message}"));
    ui.set_capabilities(PlatformCapabilities {
        os_build: os_version::windows_build()?,
        ..Default::default()
    });
    let mut config = AppConfig::default();
    ui.open_settings(config.clone(), Vec::new());
    let hwnd = ui.0.borrow().settings.as_ref().unwrap().hwnd().unwrap();
    assert_eq!(read_affinity(hwnd)?, WDA_EXCLUDEFROMCAPTURE.0);
    let dpi = window_dpi(hwnd).unwrap();
    let px = |dip| dip_to_px(dip, dpi) as i32;
    click(hwnd, px(500.0), px(430.0));
    let owner = message_window()?;
    let mut manager = WindowsHotkeys::new(owner.as_raw().unwrap(), events.clone());
    ui.drain_actions(&mut manager);
    assert_eq!(
        *events.0.lock().unwrap(),
        [AppEvent::SetExcludeFromCapture(false)]
    );
    set_excluded(false)?;
    assert_eq!(read_affinity(hwnd)?, WDA_NONE.0);

    ui.close_settings();
    config.general.exclude_from_capture = false;
    ui.open_settings(config, Vec::new());
    let reopened = ui.0.borrow().settings.as_ref().unwrap().hwnd().unwrap();
    assert_eq!(read_affinity(reopened)?, WDA_NONE.0);
    set_excluded(true)?;
    assert_eq!(read_affinity(reopened)?, WDA_EXCLUDEFROMCAPTURE.0);
    Ok(())
}

struct Empty;

impl WindowProcedure for Empty {
    fn message(&mut self, _: HWND, _: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        None
    }
}

fn message_window() -> Result<OwnedHwnd> {
    static CLASS: WindowClass = WindowClass::new("Pinlet.Test.UiHotkey", WNDCLASS_STYLES(0));
    CLASS.create(
        WindowOptions {
            title: "",
            frame: ScreenRect::default(),
            style: WINDOW_STYLE(0),
            extended_style: WINDOW_EX_STYLE(0),
            owner: Some(HWND_MESSAGE),
        },
        Empty,
    )
}

fn point(x: i32, y: i32) -> LPARAM {
    LPARAM((u32::from(x as u16) | u32::from(y as u16) << 16) as isize)
}

fn click(hwnd: HWND, x: i32, y: i32) {
    send(hwnd, WM_LBUTTONDOWN, WPARAM(1), point(x, y));
    send(hwnd, WM_LBUTTONUP, WPARAM(0), point(x, y));
}

fn send(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: These argument values carry no pointers and target our live same-thread fixture.
    unsafe { SendMessageW(hwnd, message, Some(wparam), Some(lparam)) }
}
