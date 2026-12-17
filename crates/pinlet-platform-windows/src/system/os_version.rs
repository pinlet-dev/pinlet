use std::mem::size_of;

use windows::{
    core::{w, Result},
    Win32::{
        Foundation::NTSTATUS,
        UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK},
    },
};

pub const MIN_WINDOWS_BUILD: u32 = 19_041;

#[repr(C)]
struct RtlOsVersionInfo {
    size: u32,
    major: u32,
    minor: u32,
    build: u32,
    platform_id: u32,
    service_pack: [u16; 128],
}

// The generated binding requires features outside the architecture's allow-list.
#[link(name = "ntdll")]
extern "system" {
    fn RtlGetVersion(version: *mut RtlOsVersionInfo) -> NTSTATUS;
}

pub fn windows_build() -> Result<u32> {
    let mut version = RtlOsVersionInfo {
        size: size_of::<RtlOsVersionInfo>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform_id: 0,
        service_pack: [0; 128],
    };
    // SAFETY: This writable structure has the RTL_OSVERSIONINFOW ABI and its size field is set.
    unsafe { RtlGetVersion(&mut version) }.ok()?;
    Ok(version.build)
}

pub const fn supports_build(build: u32) -> bool {
    build >= MIN_WINDOWS_BUILD
}

/// Checks the startup requirement before the runtime creates any application windows.
pub fn require_supported_windows() -> std::result::Result<u32, String> {
    let error = match windows_build() {
        Ok(build) if supports_build(build) => return Ok(build),
        Ok(build) => {
            format!("Windows build {build} is below the required build {MIN_WINDOWS_BUILD}")
        }
        Err(error) => format!("Could not verify the Windows version: {error}"),
    };
    // SAFETY: The dialog takes two static, NUL-terminated strings and has no owner yet.
    unsafe {
        MessageBoxW(
            None,
            w!("Pinlet requires Windows 10 version 2004 (build 19041) or later."),
            w!("Pinlet"),
            MB_ICONERROR | MB_OK,
        )
    };
    Err(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_threshold_is_inclusive() {
        assert!(!supports_build(19_040));
        assert!(supports_build(19_041));
        assert!(supports_build(22_000));
    }

    #[test]
    fn version_buffer_matches_windows_abi() {
        assert_eq!(size_of::<RtlOsVersionInfo>(), 276);
        assert_eq!(std::mem::align_of::<RtlOsVersionInfo>(), 4);
    }
}
