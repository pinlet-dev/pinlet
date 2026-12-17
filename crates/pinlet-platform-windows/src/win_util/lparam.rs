use windows::Win32::Foundation::LPARAM;

pub const fn loword(value: usize) -> u16 {
    value as u16
}

pub const fn hiword(value: usize) -> u16 {
    (value >> 16) as u16
}

/// Equivalent to Win32 `GET_X_LPARAM`, including sign extension.
pub const fn get_x_lparam(value: LPARAM) -> i32 {
    loword(value.0 as usize) as i16 as i32
}

/// Equivalent to Win32 `GET_Y_LPARAM`, including sign extension.
pub const fn get_y_lparam(value: LPARAM) -> i32 {
    hiword(value.0 as usize) as i16 as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_mouse_coordinates_are_independent() {
        let left = LPARAM(0x0064_f600);
        assert_eq!((get_x_lparam(left), get_y_lparam(left)), (-2560, 100));

        let above = LPARAM(0xfc7c_0014_u32 as i32 as isize);
        assert_eq!((get_x_lparam(above), get_y_lparam(above)), (20, -900));

        let limits = LPARAM(0x8000_7fff_u32 as i32 as isize);
        assert_eq!(
            (get_x_lparam(limits), get_y_lparam(limits)),
            (32767, -32768)
        );
    }

    #[test]
    fn word_fields_remain_unsigned() {
        assert_eq!(loword(0x1234_ffff), u16::MAX);
        assert_eq!(hiword(0x1_8000_1234_u64 as usize), 0x8000);
    }
}
