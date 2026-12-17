use std::{
    cell::Cell,
    marker::PhantomData,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle as StdOwnedHandle},
    rc::Rc,
};

use pinlet_core::geometry::PhysPoint;
use windows::{
    core::{Error, Result, PCWSTR},
    Win32::{
        Foundation::{ERROR_INVALID_WINDOW_HANDLE, E_FAIL, HANDLE, HWND, LPARAM, WPARAM},
        Graphics::Gdi::{
            CreateCompatibleDC, CreateRectRgn, DeleteDC, DeleteObject, GetDC, ReleaseDC,
            SelectObject, SetWindowRgn, HBITMAP, HDC, HGDIOBJ, HRGN,
        },
        System::Com::{CoInitializeEx, CoUninitialize, COINIT},
        UI::WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, DestroyWindow, PostMessageW,
            SetForegroundWindow, TrackPopupMenuEx, HICON, HMENU, MENU_ITEM_FLAGS, MF_POPUP,
            MF_SEPARATOR, MF_STRING, TPM_RETURNCMD, TPM_RIGHTBUTTON, TRACK_POPUP_MENU_FLAGS,
            WM_NULL,
        },
    },
};

use super::wstr::to_wide_nul;

/// Owns a kernel handle released by `CloseHandle`.
pub struct OwnedHandle(StdOwnedHandle);

impl OwnedHandle {
    /// Takes ownership of a handle, filtering Win32's two invalid-handle sentinels.
    ///
    /// # Safety
    ///
    /// A non-sentinel handle must be live, uniquely owned, and require `CloseHandle`.
    /// Pseudohandles and handles borrowed from other owners do not qualify.
    pub unsafe fn from_raw(handle: HANDLE) -> Option<Self> {
        if handle.is_invalid() {
            return None;
        }
        // SAFETY: The caller transfers exclusive CloseHandle ownership of this handle.
        Some(Self(unsafe { StdOwnedHandle::from_raw_handle(handle.0) }))
    }

    pub fn as_raw(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
}

/// Owns a window on its creating thread. The window procedure clears the handle
/// at `WM_NCDESTROY`, including when the OS destroys the window before the owner drops.
pub struct OwnedHwnd(Rc<Cell<Option<HWND>>>);

impl OwnedHwnd {
    pub(super) fn track(window: Rc<Cell<Option<HWND>>>) -> Self {
        Self(window)
    }

    pub fn as_raw(&self) -> Option<HWND> {
        self.0.get()
    }

    pub fn close(&self) -> Result<()> {
        if let Some(window) = self.as_raw() {
            // SAFETY: The handle belongs to our window on this thread and is cleared at destruction.
            unsafe { DestroyWindow(window) }?;
        }
        Ok(())
    }
}

impl Drop for OwnedHwnd {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// Owns an icon loaded without the shared-icon flag.
pub(crate) struct OwnedIcon(HICON);

impl OwnedIcon {
    /// Takes ownership of an icon.
    ///
    /// # Safety
    ///
    /// The icon must be live, exclusively owned, and released by DestroyIcon.
    pub(crate) unsafe fn from_raw(icon: HICON) -> Self {
        Self(icon)
    }

    pub(crate) fn as_raw(&self) -> HICON {
        self.0
    }
}

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        // SAFETY: This guard owns a non-shared icon.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

/// Owns a popup menu, including submenus transferred to it by Win32.
pub(crate) struct OwnedMenu(HMENU);

impl OwnedMenu {
    pub(crate) fn popup() -> Result<Self> {
        // SAFETY: CreatePopupMenu returns a new menu owned by the caller.
        let menu = unsafe { CreatePopupMenu() }?;
        Ok(Self(menu))
    }

    pub(crate) fn as_raw(&self) -> HMENU {
        self.0
    }

    pub(crate) fn item(&self, command: u32, title: &str, flags: MENU_ITEM_FLAGS) -> Result<()> {
        self.append(flags | MF_STRING, command as usize, title)
    }

    pub(crate) fn submenu(&self, title: &str, child: Self) -> Result<()> {
        self.append(MF_POPUP, child.as_raw().0 as usize, title)?;
        // The parent menu now owns the attached submenu.
        std::mem::forget(child);
        Ok(())
    }

    pub(crate) fn separator(&self) -> Result<()> {
        // SAFETY: For a separator only the live menu and MF_SEPARATOR flag are used.
        unsafe { AppendMenuW(self.as_raw(), MF_SEPARATOR, 0, PCWSTR::null()) }
    }

    pub(crate) fn choose(
        &self,
        owner: HWND,
        point: PhysPoint,
        flags: TRACK_POPUP_MENU_FLAGS,
    ) -> u32 {
        let flags = flags | TPM_RETURNCMD | TPM_RIGHTBUTTON;
        // SAFETY: The caller owns the top-level HWND on this thread and the
        // popup handle remains live through tracking. No optional pointers are passed.
        unsafe {
            let _ = SetForegroundWindow(owner);
            let result = TrackPopupMenuEx(self.as_raw(), flags.0, point.x, point.y, owner, None);
            let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
            result.0 as u32
        }
    }

    fn append(&self, flags: MENU_ITEM_FLAGS, item: usize, title: &str) -> Result<()> {
        let text = title.replace('&', "&&").replace('\0', "�");
        let wide = to_wide_nul(text)?;
        // SAFETY: The live menu, optional submenu, and terminated string remain valid for this call.
        unsafe { AppendMenuW(self.as_raw(), flags, item, PCWSTR(wide.as_ptr())) }
    }
}

impl Drop for OwnedMenu {
    fn drop(&mut self) {
        // SAFETY: This guard owns the menu, and Windows destroys its attached submenus.
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

enum DcCleanup {
    Release(Option<HWND>),
    Delete,
}

/// A screen, window, or compatible memory DC, released on its acquiring thread.
pub struct OwnedHdc<'window> {
    raw: HDC,
    cleanup: DcCleanup,
    _window: PhantomData<&'window OwnedHwnd>,
}

impl OwnedHdc<'static> {
    pub fn screen() -> Result<Self> {
        Self::get(None)
    }

    pub fn compatible(reference: Option<&OwnedHdc<'_>>) -> Result<Self> {
        // SAFETY: The optional borrowed DC remains valid for the call. The result is a new DC.
        let raw = unsafe { CreateCompatibleDC(reference.map(OwnedHdc::as_raw)) };
        Self::new(raw, DcCleanup::Delete, "CreateCompatibleDC")
    }
}

impl<'window> OwnedHdc<'window> {
    /// Borrows the window owner for the lifetime of the client DC.
    pub fn for_window(window: &'window OwnedHwnd) -> Result<Self> {
        let hwnd = window
            .as_raw()
            .ok_or_else(|| Error::from_hresult(ERROR_INVALID_WINDOW_HANDLE.to_hresult()))?;
        Self::get(Some(hwnd))
    }

    pub fn as_raw(&self) -> HDC {
        self.raw
    }

    fn get(window: Option<HWND>) -> Result<Self> {
        // SAFETY: The optional handle is the live window borrowed by for_window, or absent for the screen.
        let raw = unsafe { GetDC(window) };
        Self::new(raw, DcCleanup::Release(window), "GetDC")
    }

    fn new(raw: HDC, cleanup: DcCleanup, operation: &str) -> Result<Self> {
        if raw.is_invalid() {
            return Err(Error::new(
                E_FAIL,
                format!("{operation} did not return a DC"),
            ));
        }
        Ok(Self {
            raw,
            cleanup,
            _window: PhantomData,
        })
    }
}

impl Drop for OwnedHdc<'_> {
    fn drop(&mut self) {
        match self.cleanup {
            DcCleanup::Release(window) => {
                // SAFETY: This DC came from GetDC for the same window on this thread.
                let _ = unsafe { ReleaseDC(window, self.raw) };
            }
            DcCleanup::Delete => {
                // SAFETY: This is the compatible DC returned by CreateCompatibleDC.
                let _ = unsafe { DeleteDC(self.raw) };
            }
        }
    }
}

/// Owns a GDI bitmap that is deleted once it is no longer selected.
pub(crate) struct OwnedBitmap(HBITMAP);

impl OwnedBitmap {
    /// # Safety
    ///
    /// The caller transfers a live, uniquely owned bitmap not selected into a DC.
    pub(crate) unsafe fn from_raw(bitmap: HBITMAP) -> Self {
        Self(bitmap)
    }
}

impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        // SAFETY: The bitmap is owned by this guard. Selection borrows it until restoration.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

/// Owns a GDI region until it is transferred to a window.
pub(crate) struct OwnedRegion(HRGN);

impl OwnedRegion {
    pub(crate) fn empty() -> Result<Self> {
        // SAFETY: This creates a new, empty region owned by the caller.
        let region = unsafe { CreateRectRgn(0, 0, 0, 0) };
        if region.is_invalid() {
            return Err(Error::new(
                E_FAIL,
                "Could not create an empty window region",
            ));
        }
        Ok(Self(region))
    }

    pub(crate) fn assign(self, hwnd: HWND) -> Result<()> {
        // SAFETY: The region is live and uniquely owned. Win32 takes it only on success.
        if unsafe { SetWindowRgn(hwnd, Some(self.0), true) } == 0 {
            return Err(Error::new(E_FAIL, "Could not assign the window region"));
        }
        std::mem::forget(self);
        Ok(())
    }
}

impl Drop for OwnedRegion {
    fn drop(&mut self) {
        // SAFETY: This guard still owns the live region.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

/// Restores the previous bitmap before the borrowed DC and bitmap are released.
pub(crate) struct SelectedBitmap<'a, 'window> {
    dc: &'a mut OwnedHdc<'window>,
    _bitmap: &'a mut OwnedBitmap,
    previous: HGDIOBJ,
}

impl<'a, 'window> SelectedBitmap<'a, 'window> {
    pub(crate) fn new(dc: &'a mut OwnedHdc<'window>, bitmap: &'a mut OwnedBitmap) -> Result<Self> {
        // SAFETY: Both resources remain live and borrowed until the previous object is restored.
        let previous = unsafe { SelectObject(dc.as_raw(), bitmap.0.into()) };
        if previous.is_invalid() {
            return Err(Error::new(
                E_FAIL,
                "SelectObject failed for the capture bitmap",
            ));
        }
        Ok(Self {
            dc,
            _bitmap: bitmap,
            previous,
        })
    }

    pub(crate) fn dc(&self) -> HDC {
        self.dc.as_raw()
    }
}

impl Drop for SelectedBitmap<'_, '_> {
    fn drop(&mut self) {
        // SAFETY: This live DC still has the selection made by this guard.
        let _ = unsafe { SelectObject(self.dc.as_raw(), self.previous) };
    }
}

/// Balances one successful COM initialization on the calling thread.
pub struct ComScope(PhantomData<Rc<()>>);

impl ComScope {
    pub fn initialize(apartment: COINIT) -> Result<Self> {
        // SAFETY: The reserved argument is null. The guard balances S_OK and S_FALSE on this thread.
        unsafe { CoInitializeEx(None, apartment) }.ok()?;
        Ok(Self(PhantomData))
    }
}

impl Drop for ComScope {
    fn drop(&mut self) {
        // SAFETY: This thread has a matching successful CoInitializeEx for this guard.
        unsafe { CoUninitialize() };
    }
}
