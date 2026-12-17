use std::mem::size_of;

use pinlet_ui::Theme;
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INVALID_DATA, ERROR_PATH_NOT_FOUND},
        System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
    },
};

/// Reads the current user's theme for apps. An unset value uses the Windows light default.
pub fn app_theme() -> Result<Theme> {
    let mut value = 0_u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: The names are terminated and the writable DWORD and size live through the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    match status {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => return Ok(Theme::light()),
        status => status.ok()?,
    }
    if size != size_of::<u32>() as u32 {
        return Err(ERROR_INVALID_DATA.to_hresult().into());
    }
    Ok(decode_app_theme(value))
}

fn decode_app_theme(value: u32) -> Theme {
    if value == 0 {
        Theme::dark()
    } else {
        Theme::light()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonzero_theme_value_uses_light_mode() {
        assert_eq!(decode_app_theme(0), Theme::dark());
        assert_eq!(decode_app_theme(1), Theme::light());
        assert_eq!(decode_app_theme(2), Theme::light());
    }
}
