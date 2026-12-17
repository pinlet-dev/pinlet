use std::{
    ffi::OsString,
    fs,
    io::{self, ErrorKind},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use pinlet_platform::PlatformPaths;
use windows::{
    core::{BOOL, GUID, HRESULT, PCWSTR, PWSTR},
    Win32::{
        Foundation::HANDLE,
        System::Com::CoTaskMemFree,
        UI::Shell::{
            FOLDERID_LocalAppData, FOLDERID_Pictures, FOLDERID_RoamingAppData, FOLDERID_Videos,
            KF_FLAG_DONT_VERIFY,
        },
    },
};

use crate::win_util::wstr::to_wide_nul;

// The generated Result<PWSTR> projection drops the out pointer on failure.
// The Shell API requires freeing it even when the HRESULT reports an error.
windows::core::link!("shell32.dll" "system" fn SHGetKnownFolderPath(
    folder: *const GUID,
    flags: u32,
    token: HANDLE,
    output: *mut PWSTR,
) -> HRESULT);

// The Storage_FileSystem feature is outside the allow-list. This is the Win32 SDK signature.
windows::core::link!("kernel32.dll" "system" fn MoveFileExW(
    existing: PCWSTR,
    destination: PCWSTR,
    flags: u32
) -> BOOL);

/// Renames a fully written file on the same volume, failing if the destination exists.
pub fn rename_new_file(existing: &Path, destination: &Path) -> io::Result<()> {
    let wide_path = |path: &Path| {
        to_wide_nul(path)
            .map_err(|error| io::Error::new(ErrorKind::InvalidInput, error.to_string()))
    };
    let existing = wide_path(existing)?;
    let destination = wide_path(destination)?;
    // SAFETY: Both UTF-16 paths stay live and terminated. Zero flags prevent replacing
    // a destination and prevent a copy-and-delete move across volumes.
    let moved = unsafe { MoveFileExW(PCWSTR(existing.as_ptr()), PCWSTR(destination.as_ptr()), 0) };
    if moved.as_bool() {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub fn resolve() -> Result<PlatformPaths, String> {
    let exe_path = std::env::current_exe()
        .map_err(|error| format!("Could not identify the Pinlet executable: {error}"))?;
    resolve_for(exe_path)
}

fn resolve_for(exe_path: PathBuf) -> Result<PlatformPaths, String> {
    let exe_dir = exe_path
        .parent()
        .ok_or("Pinlet executable has no parent directory")?;
    let marker = exe_dir.join("pinlet.portable");
    match fs::metadata(&marker) {
        Ok(metadata) if metadata.is_file() => {
            let data = exe_dir.join("data");
            return Ok(PlatformPaths {
                config_dir: data.clone(),
                cache_dir: data.join("cache"),
                log_dir: data.join("logs"),
                default_save_dir: data.join("Pictures"),
                default_recording_dir: data.join("Videos"),
                web_profile_dir: data.join("WebViewProfile"),
                native_host_dir: data.join("nm"),
                exe_path,
            });
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Could not check {}: {error}", marker.display())),
    }

    let roaming = known_folder(&FOLDERID_RoamingAppData, "RoamingAppData")?;
    let local = known_folder(&FOLDERID_LocalAppData, "LocalAppData")?.join("Pinlet");
    let pictures = known_folder(&FOLDERID_Pictures, "Pictures")?;
    let videos = known_folder(&FOLDERID_Videos, "Videos").unwrap_or_else(|_| pictures.clone());
    Ok(PlatformPaths {
        config_dir: roaming.join("Pinlet"),
        cache_dir: local.join("cache"),
        log_dir: local.join("logs"),
        default_save_dir: pictures.join("Pinlet"),
        default_recording_dir: videos.join("Pinlet"),
        web_profile_dir: local.join("WebViewProfile"),
        native_host_dir: local.join("nm"),
        exe_path,
    })
}

struct ShellPath(PWSTR);

impl Drop for ShellPath {
    fn drop(&mut self) {
        // SAFETY: The pointer is null or was allocated by SHGetKnownFolderPath.
        unsafe { CoTaskMemFree(Some(self.0.as_ptr().cast())) };
    }
}

fn known_folder(folder: &GUID, name: &str) -> Result<PathBuf, String> {
    let mut output = ShellPath(PWSTR::null());
    // SAFETY: The GUID reference and writable pointer slot are valid. A null token selects
    // the current user. ShellPath releases any output on all return paths.
    unsafe {
        SHGetKnownFolderPath(
            folder,
            KF_FLAG_DONT_VERIFY.0 as u32,
            HANDLE::default(),
            &mut output.0,
        )
    }
    .ok()
    .map_err(|error| format!("Could not resolve the Windows {name} folder: {error}"))?;
    if output.0.is_null() {
        return Err(format!("Windows returned no path for the {name} folder"));
    }
    // SAFETY: Successful SHGetKnownFolderPath returns a NUL-terminated UTF-16 allocation.
    let path = PathBuf::from(OsString::from_wide(unsafe { output.0.as_wide() }));
    if !path.is_absolute() {
        return Err(format!(
            "Windows returned a non-absolute path for the {name} folder"
        ));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn file_marker_switches_every_data_directory_to_executable_sibling() {
        struct TestDir(PathBuf);
        impl Drop for TestDir {
            fn drop(&mut self) {
                let _ = fs::remove_file(self.0.join("pinlet.portable"));
                let _ = fs::remove_dir(&self.0);
            }
        }

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("pinlet-portable-{}-{now}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let dir = TestDir(dir);
        let exe_path = dir.0.join("pinlet.exe");
        fs::write(dir.0.join("pinlet.portable"), []).unwrap();

        let data = dir.0.join("data");
        let paths = resolve_for(exe_path.clone()).unwrap();
        assert_eq!(paths.config_dir, data);
        assert_eq!(paths.cache_dir, data.join("cache"));
        assert_eq!(paths.log_dir, data.join("logs"));
        assert_eq!(paths.default_save_dir, data.join("Pictures"));
        assert_eq!(paths.exe_path, exe_path);
        assert!(!data.exists());
    }

    #[test]
    #[ignore = "reads known folders of the current Windows user"]
    fn known_folders_produce_absolute_installed_paths() {
        let exe = std::env::temp_dir()
            .join("pinlet-unmarked-path")
            .join("pinlet.exe");
        let paths = resolve_for(exe).unwrap();
        assert!(paths.config_dir.is_absolute());
        assert!(paths.cache_dir.is_absolute());
        assert!(paths.log_dir.is_absolute());
        assert!(paths.default_save_dir.is_absolute());
        assert_eq!(paths.config_dir.file_name().unwrap(), "Pinlet");
        assert_eq!(paths.default_save_dir.file_name().unwrap(), "Pinlet");
        assert_eq!(paths.cache_dir.parent(), paths.log_dir.parent());
    }
}
