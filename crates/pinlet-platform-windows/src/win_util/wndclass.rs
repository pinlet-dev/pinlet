use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    num::NonZeroU16,
    ptr,
    rc::Rc,
    sync::Mutex,
};

use pinlet_core::geometry::ScreenRect;
use windows::{
    core::{Error, Result, PCWSTR},
    Win32::{
        Foundation::{
            GetLastError, SetLastError, ERROR_SUCCESS, E_FAIL, E_INVALIDARG, HINSTANCE, HWND,
            LPARAM, LRESULT, WPARAM,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, GetSystemMetrics, GetWindowLongPtrW, LoadCursorW,
            LoadImageW, RegisterClassExW, SetWindowLongPtrW, CREATESTRUCTW, GWLP_USERDATA, HICON,
            IDC_ARROW, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, SM_CXSMICON, SM_CYSMICON,
            WINDOW_EX_STYLE, WINDOW_STYLE, WM_NCCREATE, WM_NCDESTROY, WNDCLASSEXW, WNDCLASS_STYLES,
        },
    },
};

use super::{raii::OwnedHwnd, wstr::to_wide_nul};
use crate::system::capture_affinity;

pub trait WindowProcedure: 'static {
    /// Returns a result for handled messages. `None` delegates to `DefWindowProcW`.
    /// `WM_NCDESTROY` always runs the default procedure for native cleanup.
    fn message(
        &mut self,
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT>;
}

pub struct WindowOptions<'a> {
    pub title: &'a str,
    /// Initial outer bounds of a top-level window, in virtual-desktop physical pixels.
    pub frame: ScreenRect,
    pub style: WINDOW_STYLE,
    pub extended_style: WINDOW_EX_STYLE,
    /// Optional owner, or `HWND_MESSAGE` for a message-only window.
    pub owner: Option<HWND>,
}

/// Embedded Windows icon resource ID for Pinlet's main application icon (`assets/icons/app.ico`).
pub(crate) const APP_ICON_RESOURCE: usize = 101;

/// A process-local class. Keep one static instance per class name.
pub struct WindowClass {
    name: &'static str,
    style: WNDCLASS_STYLES,
    arrow_cursor: bool,
    app_icon: bool,
    capture_affinity: bool,
    atom: Mutex<Option<NonZeroU16>>,
}

impl WindowClass {
    pub const fn new(name: &'static str, style: WNDCLASS_STYLES) -> Self {
        Self {
            name,
            style,
            arrow_cursor: false,
            app_icon: false,
            capture_affinity: false,
            atom: Mutex::new(None),
        }
    }

    pub(crate) const fn with_arrow_cursor(mut self) -> Self {
        self.arrow_cursor = true;
        self
    }

    pub(crate) const fn with_app_icon(mut self) -> Self {
        self.app_icon = true;
        self
    }

    pub(crate) const fn with_capture_affinity(mut self) -> Self {
        self.capture_affinity = true;
        self
    }

    /// Registers the class on demand and creates a window on the calling UI thread.
    pub fn create(
        &self,
        options: WindowOptions<'_>,
        handler: impl WindowProcedure,
    ) -> Result<OwnedHwnd> {
        let title = to_wide_nul(options.title)?;
        let width = i32::try_from(options.frame.w)
            .map_err(|_| Error::new(E_INVALIDARG, "Window width exceeds Win32's i32 range"))?;
        let height = i32::try_from(options.frame.h)
            .map_err(|_| Error::new(E_INVALIDARG, "Window height exceeds Win32's i32 range"))?;
        // SAFETY: A null name queries the running executable's module, which outlives the class.
        let instance = HINSTANCE(unsafe { GetModuleHandleW(PCWSTR::null()) }?.0);
        let atom = self.register_once(instance)?;

        let state = Rc::new(DispatchState {
            window: Rc::default(),
            handler: RefCell::new(Box::new(handler)),
            capture_affinity: self.capture_affinity,
        });
        let creation_data = &raw const state;
        let window = CREATING
            .with(|pending| {
                let previous = pending.replace(creation_data);
                // SAFETY: The registered atom belongs to this module. The title and state pointer
                // live throughout synchronous creation. The trampoline takes its own state reference.
                let result = unsafe {
                    CreateWindowExW(
                        options.extended_style,
                        PCWSTR(atom.get() as usize as *const u16),
                        PCWSTR(title.as_ptr()),
                        options.style,
                        options.frame.x,
                        options.frame.y,
                        width,
                        height,
                        options.owner,
                        None,
                        Some(instance),
                        Some(creation_data.cast()),
                    )
                };
                pending.set(previous);
                result
            })
            .map_err(|error| {
                if error.code().is_ok() {
                    Error::new(E_FAIL, "CreateWindowExW stopped during window creation")
                } else {
                    error
                }
            })?;
        if state.window.get() != Some(window) {
            return Err(Error::new(E_FAIL, "Window was destroyed during creation"));
        }
        let owned = OwnedHwnd::track(Rc::clone(&state.window));
        if self.capture_affinity {
            capture_affinity::track(&state.window, window)?;
        }
        Ok(owned)
    }

    fn register_once(&self, instance: HINSTANCE) -> Result<NonZeroU16> {
        let mut registered = self
            .atom
            .lock()
            .map_err(|_| Error::new(E_FAIL, "Window class registration lock was poisoned"))?;
        if let Some(atom) = *registered {
            return Ok(atom);
        }

        let name = to_wide_nul(self.name)?;
        let cursor = if self.arrow_cursor {
            // SAFETY: IDC_ARROW is a shared system cursor that needs no explicit release.
            unsafe { LoadCursorW(None, IDC_ARROW) }?
        } else {
            Default::default()
        };
        let (icon, small_icon) = if self.app_icon {
            load_class_icons(instance)
        } else {
            (HICON::default(), HICON::default())
        };
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: self.style,
            lpfnWndProc: Some(trampoline),
            hInstance: instance,
            hIcon: icon,
            hCursor: cursor,
            lpszClassName: PCWSTR(name.as_ptr()),
            hIconSm: small_icon,
            ..Default::default()
        };
        // SAFETY: The class layout and name are valid for registration, and the callback is static.
        let atom =
            NonZeroU16::new(unsafe { RegisterClassExW(&class) }).ok_or_else(Error::from_thread)?;
        *registered = Some(atom);
        Ok(atom)
    }
}

fn load_class_icons(instance: HINSTANCE) -> (HICON, HICON) {
    let resource = PCWSTR(APP_ICON_RESOURCE as *const u16);
    // SAFETY: Integer resource 101 is embedded in pinlet.exe. LR_SHARED lets Windows manage the
    // handle lifetime for the process. Missing resources (e.g., library test binaries) fall back to 0.
    let large = unsafe {
        LoadImageW(
            Some(instance),
            resource,
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        )
    }
    .ok()
    .map(|handle| HICON(handle.0))
    .unwrap_or_default();
    // SAFETY: System metric indices require no caller-owned memory.
    let (sm_w, sm_h) = unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) };
    // SAFETY: Same shared-resource contract as above, loading the small icon frame for the class.
    let small = unsafe { LoadImageW(Some(instance), resource, IMAGE_ICON, sm_w, sm_h, LR_SHARED) }
        .ok()
        .map(|handle| HICON(handle.0))
        .unwrap_or_default();
    (large, small)
}

struct DispatchState {
    window: Rc<Cell<Option<HWND>>>,
    handler: RefCell<Box<dyn WindowProcedure>>,
    capture_affinity: bool,
}

thread_local! {
    // WM_NCCREATE can attach only a payload supplied by this thread's current CreateWindowExW call.
    static CREATING: Cell<*const Rc<DispatchState>> = const { Cell::new(ptr::null()) };
}

unsafe extern "system" fn trampoline(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE && !attach(window, lparam) {
        return LRESULT(0);
    }

    if let Some(result) = dispatch(window, message, wparam, lparam) {
        return result;
    }
    // SAFETY: These are the original arguments given to the registered Win32 procedure.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn attach(window: HWND, lparam: LPARAM) -> bool {
    CREATING.with(|pending| {
        let data = pending.get();
        if data.is_null() || lparam.0 == 0 {
            return false;
        }
        // SAFETY: In WM_NCCREATE, Win32 supplies a CREATESTRUCTW for the duration of the callback.
        let creation = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        if creation.lpCreateParams.cast_const() != data.cast() {
            return false;
        }
        pending.set(ptr::null());

        // SAFETY: The matching create call holds this Rc on its stack throughout the callback.
        let state = unsafe { &*data };
        let raw = Rc::into_raw(Rc::clone(state));
        // SAFETY: Our new window owns this empty userdata slot. The retained Rc backs the pointer.
        let installed = unsafe {
            SetLastError(ERROR_SUCCESS);
            SetWindowLongPtrW(window, GWLP_USERDATA, raw as isize) != 0
                || GetLastError() == ERROR_SUCCESS
        };
        if installed {
            state.window.set(Some(window));
        } else {
            // SAFETY: The slot did not take ownership of the strong count from Rc::into_raw.
            drop(unsafe { Rc::from_raw(raw) });
        }
        installed
    })
}

fn dispatch(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    let destroying = message == WM_NCDESTROY;
    // SAFETY: This procedure exclusively controls its own window's GWLP_USERDATA slot.
    let data = unsafe {
        if destroying {
            SetWindowLongPtrW(window, GWLP_USERDATA, 0)
        } else {
            GetWindowLongPtrW(window, GWLP_USERDATA)
        }
    } as *const DispatchState;
    if data.is_null() {
        return None;
    }

    // SAFETY: A non-null slot contains a strong pointer installed by attach on this thread.
    // Destruction takes that count from the slot. Other messages retain a count across reentry.
    let state = unsafe {
        if !destroying {
            Rc::increment_strong_count(data);
        }
        Rc::from_raw(data)
    };
    if destroying {
        state.window.set(None);
        if state.capture_affinity {
            capture_affinity::forget_destroyed();
        }
        if let Ok(mut handler) = state.handler.try_borrow_mut() {
            handler.message(window, message, wparam, lparam);
        }
        return None;
    }

    let Ok(mut handler) = state.handler.try_borrow_mut() else {
        return Some(LRESULT(0));
    };
    let result = handler.message(window, message, wparam, lparam);
    // A synchronous callback can destroy its own window. The retained state lives
    // until the last active callback returns, but the old HWND can no longer be used.
    result.or_else(|| state.window.get().is_none().then_some(LRESULT(0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyWindow, SendMessageW, HWND_MESSAGE, WM_APP, WM_CREATE,
    };

    const OUTER_MESSAGE: u32 = WM_APP + 100;
    const NESTED_MESSAGE: u32 = WM_APP + 101;
    const DESTROY_MESSAGE: u32 = WM_APP + 102;
    static TEST_CLASS: WindowClass = WindowClass::new("Pinlet.WndClass.Test", WNDCLASS_STYLES(0));

    #[derive(Default)]
    struct Counts {
        nested: Cell<usize>,
        nested_result: Cell<isize>,
        destroy_succeeded: Cell<bool>,
        nc_destroy: Cell<usize>,
        drops: Cell<usize>,
    }

    struct Probe {
        counts: Rc<Counts>,
        reject_at: Option<u32>,
    }

    impl WindowProcedure for Probe {
        fn message(&mut self, window: HWND, message: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
            if self.reject_at == Some(message) {
                return Some(LRESULT(if message == WM_CREATE { -1 } else { 0 }));
            }
            match message {
                OUTER_MESSAGE => {
                    self.counts
                        .nested_result
                        .set(send(window, NESTED_MESSAGE).0);
                    return Some(LRESULT(43));
                }
                NESTED_MESSAGE => {
                    self.counts.nested.set(self.counts.nested.get() + 1);
                    return Some(LRESULT(91));
                }
                DESTROY_MESSAGE => {
                    // SAFETY: This callback is running for our live test window on its owner thread.
                    self.counts
                        .destroy_succeeded
                        .set(unsafe { DestroyWindow(window) }.is_ok());
                }
                WM_NCDESTROY => self.counts.nc_destroy.set(self.counts.nc_destroy.get() + 1),
                _ => {}
            }
            None
        }
    }

    impl Drop for Probe {
        fn drop(&mut self) {
            self.counts.drops.set(self.counts.drops.get() + 1);
        }
    }

    fn create(counts: &Rc<Counts>, reject_at: Option<u32>) -> Result<OwnedHwnd> {
        TEST_CLASS.create(
            WindowOptions {
                title: "",
                frame: ScreenRect::default(),
                style: WINDOW_STYLE(0),
                extended_style: WINDOW_EX_STYLE(0),
                owner: Some(HWND_MESSAGE),
            },
            Probe {
                counts: Rc::clone(counts),
                reject_at,
            },
        )
    }

    fn send(window: HWND, message: u32) -> LRESULT {
        // SAFETY: Tests use live same-thread windows and these custom messages carry no pointers.
        unsafe { SendMessageW(window, message, None, None) }
    }

    #[test]
    fn drops_nested_messages_while_the_handler_is_borrowed() {
        let counts = Rc::new(Counts::default());
        let window = create(&counts, None).unwrap();
        let hwnd = window.as_raw().unwrap();
        assert_eq!(send(hwnd, OUTER_MESSAGE).0, 43);
        assert_eq!(counts.nested_result.get(), 0);
        assert_eq!(counts.nested.get(), 0);
        assert_eq!(send(hwnd, NESTED_MESSAGE).0, 91);
        assert_eq!(counts.nested.get(), 1);
        drop(window);
        assert_eq!(counts.nc_destroy.get(), 1);
        assert_eq!(counts.drops.get(), 1);
    }

    #[test]
    fn destruction_during_dispatch_releases_state_after_the_callback() {
        let counts = Rc::new(Counts::default());
        let window = create(&counts, None).unwrap();
        send(window.as_raw().unwrap(), DESTROY_MESSAGE);
        assert!(counts.destroy_succeeded.get());
        assert!(window.as_raw().is_none());
        assert_eq!(counts.nc_destroy.get(), 0);
        assert_eq!(counts.drops.get(), 1);
        drop(window);
        assert_eq!(counts.drops.get(), 1);
    }

    #[test]
    fn cancelling_window_creation_releases_the_handler() {
        for message in [WM_NCCREATE, WM_CREATE] {
            let counts = Rc::new(Counts::default());
            assert!(create(&counts, Some(message)).is_err());
            assert_eq!(counts.drops.get(), 1);
        }
        assert!(create(&Rc::new(Counts::default()), None).is_ok());
    }
}
