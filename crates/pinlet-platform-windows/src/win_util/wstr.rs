use std::{ffi::OsStr, os::windows::ffi::OsStrExt};

use windows::{
    core::{Error, Result},
    Win32::Foundation::E_INVALIDARG,
};

/// Encodes a Windows string with one trailing NUL. Interior NULs would truncate it.
pub fn to_wide_nul(value: impl AsRef<OsStr>) -> Result<Vec<u16>> {
    let mut wide: Vec<_> = value.as_ref().encode_wide().collect();
    if wide.contains(&0) {
        return Err(Error::new(E_INVALIDARG, "Win32 string contains a NUL"));
    }
    wide.push(0);
    Ok(wide)
}

/// Reads a fixed-width Win32 text buffer, replacing ill-formed UTF-16 for display.
pub fn from_wide_nul(buffer: &[u16]) -> String {
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_decodes_non_bmp_utf16() {
        let wide = to_wide_nul("中🪟").unwrap();
        assert_eq!(wide, [0x4e2d, 0xd83e, 0xde9f, 0]);
        assert_eq!(from_wide_nul(&wide), "中🪟");
        assert_eq!(to_wide_nul("").unwrap(), [0]);
    }

    #[test]
    fn rejects_interior_nul_and_stops_at_buffer_terminator() {
        assert!(to_wide_nul("one\0two").is_err());
        assert_eq!(from_wide_nul(&[b'A' as u16, 0, b'B' as u16]), "A");
        assert_eq!(from_wide_nul(&[0xd800]), "\u{fffd}");
        assert_eq!(from_wide_nul(&[]), "");
    }
}
