use std::{
    ffi::OsString,
    mem::size_of_val,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use pinlet_platform::AutostartService;
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{
            RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
            RRF_RT_REG_SZ,
        },
    },
};

use crate::win_util::wstr::to_wide_nul;

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE_NAME: PCWSTR = w!("Pinlet");
const MAX_RUN_COMMAND: usize = 260;

pub(crate) struct WindowsAutostart {
    exe_path: PathBuf,
}

impl WindowsAutostart {
    pub(crate) fn new(exe_path: PathBuf) -> Self {
        Self { exe_path }
    }

    /// Keeps read failures distinct from a missing registration during bootstrap.
    pub(crate) fn enabled(&self) -> Result<bool, String> {
        read_registration(RUN_KEY)
    }
}

impl AutostartService for WindowsAutostart {
    fn is_enabled(&self) -> bool {
        self.enabled().unwrap_or(false)
    }

    fn set_enabled(&mut self, on: bool) -> Result<(), String> {
        if on {
            write_registration(RUN_KEY, &self.exe_path)
        } else {
            remove_registration(RUN_KEY)
        }
    }
}

fn run_command(exe_path: &Path) -> Result<Vec<u16>, String> {
    let path = exe_path.as_os_str();
    if !exe_path.is_absolute() || path.encode_wide().any(|unit| unit == u16::from(b'"')) {
        return Err(
            "Pinlet needs an absolute, quotable executable path for launch at login".into(),
        );
    }
    let mut command = OsString::from("\"");
    command.push(path);
    command.push("\" --autostart");
    let wide = to_wide_nul(command).map_err(|error| error.to_string())?;
    if wide.len() > MAX_RUN_COMMAND + 1 {
        return Err(
            "The Pinlet launch-at-login command exceeds the Windows Run limit of 260 characters"
                .into(),
        );
    }
    Ok(wide)
}

fn read_registration(subkey: PCWSTR) -> Result<bool, String> {
    let mut command = [0_u16; MAX_RUN_COMMAND + 1];
    let mut bytes = size_of_val(&command) as u32;
    // SAFETY: The caller supplies a terminated subkey, VALUE_NAME is static, and the byte
    // count describes the writable UTF-16 buffer. HKCU is a predefined borrowed handle.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            VALUE_NAME,
            RRF_RT_REG_SZ,
            None,
            Some(command.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    match status {
        ERROR_SUCCESS => Ok(command[0] != 0),
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(false),
        status => Err(format!(
            "Could not read the Pinlet launch-at-login entry: {}",
            windows::core::Error::from_hresult(status.to_hresult())
        )),
    }
}

fn write_registration(subkey: PCWSTR, exe_path: &Path) -> Result<(), String> {
    let command = run_command(exe_path)?;
    // SAFETY: The registry names and UTF-16 command are terminated. The byte count
    // covers the command and its terminator. HKCU is a predefined borrowed handle.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            subkey,
            VALUE_NAME,
            REG_SZ.0,
            Some(command.as_ptr().cast()),
            size_of_val(command.as_slice()) as u32,
        )
    };
    status
        .ok()
        .map_err(|error| format!("Could not set the Pinlet launch-at-login entry: {error}"))
}

fn remove_registration(subkey: PCWSTR) -> Result<(), String> {
    // SAFETY: The registry names are terminated. HKCU is a predefined borrowed handle.
    let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, subkey, VALUE_NAME) };
    match status {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
        status => Err(format!(
            "Could not remove the Pinlet launch-at-login entry: {}",
            windows::core::Error::from_hresult(status.to_hresult())
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_quotes_spaces_and_preserves_utf16() {
        let path = Path::new(r"C:\Pinlet builds\图钉🪟\pinlet.exe");
        let actual = run_command(path).unwrap();
        let expected =
            to_wide_nul("\"C:\\Pinlet builds\\图钉🪟\\pinlet.exe\" --autostart").unwrap();
        assert_eq!(actual, expected);
    }

    #[test]
    fn command_rejects_ambiguous_or_overlength_paths() {
        assert!(run_command(Path::new("pinlet.exe")).is_err());
        assert!(run_command(Path::new(r#"C:\foo"bar\pinlet.exe"#)).is_err());
        assert!(run_command(Path::new("C:\\foo\0bar\\pinlet.exe")).is_err());
        let path = format!(r"C:\{}\pinlet.exe", "a".repeat(232));
        assert_eq!(
            run_command(Path::new(&path)).unwrap().len(),
            MAX_RUN_COMMAND + 1
        );
        let path = format!(r"C:\{}\pinlet.exe", "a".repeat(233));
        assert!(run_command(Path::new(&path)).is_err());
    }

    #[test]
    #[ignore = "writes a uniquely named temporary HKCU test key"]
    fn registry_value_round_trip() {
        use std::time::{SystemTime, UNIX_EPOCH};
        use windows::Win32::System::Registry::RegDeleteKeyW;

        struct TestKey(Vec<u16>);
        impl Drop for TestKey {
            fn drop(&mut self) {
                // SAFETY: This guard owns the uniquely named temporary key created by the test.
                let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(self.0.as_ptr())) };
            }
        }

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let key = TestKey(
            to_wide_nul(format!(
                r"Software\Pinlet.M2.Tests.{}.{now}",
                std::process::id()
            ))
            .unwrap(),
        );
        let subkey = PCWSTR(key.0.as_ptr());
        assert!(!read_registration(subkey).unwrap());
        remove_registration(subkey).unwrap();
        write_registration(subkey, Path::new(r"C:\Pinlet 模拟\pinlet.exe")).unwrap();
        assert!(read_registration(subkey).unwrap());
        remove_registration(subkey).unwrap();
        assert!(!read_registration(subkey).unwrap());
    }
}
