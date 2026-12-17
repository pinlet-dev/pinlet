use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use windows::{
    core::{w, Result, PCWSTR, PWSTR},
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::{
            CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        },
        UI::Shell::{
            FileOpenDialog, IFileOpenDialog, ShellExecuteW, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST,
            FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
        },
        UI::WindowsAndMessaging::SW_SHOWNORMAL,
    },
};

use crate::win_util::{raii::ComScope, wstr::to_wide_nul};

pub(crate) fn open_dir_creating(path: &Path) -> std::result::Result<(), String> {
    if let Err(error) = std::fs::create_dir_all(path) {
        return Err(format!(
            "Could not create folder {}: {error}",
            path.display()
        ));
    }
    let path = to_wide_nul(path).map_err(|error| error.to_string())?;
    // SAFETY: The existing absolute folder and verb are terminated UTF-16 strings.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(path.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        Err("Windows could not open the folder".into())
    } else {
        Ok(())
    }
}

/// Opens Windows File Explorer and highlights the specified file (`/select,"<path>"`).
pub(crate) fn reveal_in_explorer(file: &Path) -> std::result::Result<(), String> {
    let args = format!("/select,\"{}\"", file.display());
    let wide_args = to_wide_nul(&args).map_err(|error| error.to_string())?;
    // SAFETY: All wide strings are NUL-terminated and live through the synchronous shell call.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("explorer.exe"),
            PCWSTR(wide_args.as_ptr()),
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        Err("Windows could not open File Explorer".into())
    } else {
        Ok(())
    }
}

/// Launches the specified file with the user's system default application (e.g. video player).
pub(crate) fn open_with_default_app(file: &Path) -> std::result::Result<(), String> {
    let wide = to_wide_nul(file).map_err(|error| error.to_string())?;
    // SAFETY: The file path and verb are NUL-terminated UTF-16 strings.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        Err("Windows could not launch the default application".into())
    } else {
        Ok(())
    }
}

pub(super) fn pick(hwnd: HWND, title_text: &str) -> Result<Option<PathBuf>> {
    let _com = ComScope::initialize(COINIT_APARTMENTTHREADED)?;
    // SAFETY: COM is initialized on this thread and returns an owned SDK interface.
    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }?;
    let title = to_wide_nul(title_text)?;
    // SAFETY: The dialog, its live owner, and the terminated title buffer are on this UI thread.
    let displayed = unsafe {
        dialog.SetTitle(PCWSTR(title.as_ptr()))?;
        dialog.SetOptions(
            dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
        )?;
        dialog.Show(Some(hwnd))
    };
    match displayed {
        Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
        other => other?,
    }
    // SAFETY: The successful dialog has a filesystem result. The returned path is allocated by COM.
    let path = TaskString(unsafe { dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH) }?);
    let native = PCWSTR(path.0 .0);
    // SAFETY: The owned string is NUL-terminated and remains live through this copy.
    let wide = unsafe { native.as_wide() };
    Ok(Some(PathBuf::from(OsString::from_wide(wide))))
}

struct TaskString(PWSTR);

impl Drop for TaskString {
    fn drop(&mut self) {
        // SAFETY: The shell allocated this pointer with the COM task allocator.
        unsafe { CoTaskMemFree(Some(self.0 .0.cast())) };
    }
}
