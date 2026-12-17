use std::{mem, rc::Rc};

use pinlet_core::{export::encode_opaque_png, geometry::ScreenRect, image::CpuImage};
use pinlet_platform::ClipboardService;
use windows::{
    core::{w, Error, Owned, Result},
    Win32::{
        Foundation::{SetLastError, ERROR_INVALID_WINDOW_HANDLE, ERROR_SUCCESS, HANDLE, HGLOBAL},
        Graphics::Gdi::{BITMAPINFOHEADER, BITMAPV5HEADER, BI_BITFIELDS, BI_RGB, LCS_GM_IMAGES},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
                OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE},
        },
    },
};

use crate::win_util::{raii::OwnedHwnd, wstr::to_wide_nul};

// Standard Win32 values whose generated constants are in features Pinlet doesn't enable.
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;
const CF_UNICODETEXT: u32 = 13;
const LCS_SRGB: u32 = 0x7352_4742;
const DIB_HEADER_BYTES: usize = mem::size_of::<BITMAPINFOHEADER>();
const V5_HEADER_BYTES: usize = mem::size_of::<BITMAPV5HEADER>();

pub(crate) struct WindowsClipboard {
    owner: Rc<OwnedHwnd>,
}

impl WindowsClipboard {
    pub(crate) fn new(owner: Rc<OwnedHwnd>) -> Self {
        Self { owner }
    }
}

/// Writes UTF-16 text (`CF_UNICODETEXT`) to the system clipboard using a live UI-thread window.
pub(crate) fn copy_text_to_clipboard(
    owner: windows::Win32::Foundation::HWND,
    text: &str,
) -> std::result::Result<(), String> {
    let wide = to_wide_nul(text).map_err(|_| "Invalid clipboard text")?;
    let bytes: Vec<_> = wide.into_iter().flat_map(u16::to_le_bytes).collect();
    let data = global_data(&bytes).map_err(|_| "Could not prepare clipboard text")?;
    let session = ClipboardSession::open_hwnd(owner).map_err(|_| "Could not open the clipboard")?;
    session
        .empty()
        .and_then(|()| session.write(CF_UNICODETEXT, data))
        .map_err(|_| "Could not write clipboard text".into())
}

impl ClipboardService for WindowsClipboard {
    fn get_text(&mut self) -> std::result::Result<Option<String>, String> {
        // SAFETY: This query uses the standard Unicode clipboard format.
        if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) }.is_err() {
            return Ok(None);
        }
        let _session =
            ClipboardSession::open(&self.owner).map_err(|_| "Could not open the clipboard")?;
        // SAFETY: The clipboard is open and owns the returned global memory.
        let data = unsafe { GetClipboardData(CF_UNICODETEXT) }
            .map_err(|_| "Could not read clipboard text")?;
        let memory = HGLOBAL(data.0);
        // SAFETY: CF_UNICODETEXT uses an HGLOBAL that remains live while open.
        let count = unsafe { GlobalSize(memory) } / mem::size_of::<u16>();
        if count == 0 || count > 512 * 1024 {
            return Ok(None);
        }
        // SAFETY: The HGLOBAL is owned by the open clipboard. A successful lock
        // guarantees the count measured above is accessible until unlock.
        let pointer = unsafe { GlobalLock(memory) }.cast::<u16>();
        if pointer.is_null() {
            return Err("Could not lock clipboard text".into());
        }
        // SAFETY: The region is locked, aligned, and contains count UTF-16 code units.
        let text = unsafe { std::slice::from_raw_parts(pointer, count) };
        let text = text
            .split(|unit| *unit == 0)
            .next()
            .and_then(|part| String::from_utf16(part).ok());
        unlock(memory).map_err(|_| "Could not unlock clipboard text")?;
        Ok(text)
    }

    fn set_text(&mut self, text: &str) -> std::result::Result<(), String> {
        let hwnd = self
            .owner
            .as_raw()
            .ok_or_else(|| "Could not open the clipboard".to_owned())?;
        copy_text_to_clipboard(hwnd, text)
    }

    fn set_image(&mut self, img: &CpuImage) -> std::result::Result<(), String> {
        let png = {
            let bytes =
                encode_opaque_png(img).map_err(|error| format!("Encode clipboard PNG: {error}"))?;
            global_data(&bytes).map_err(|error| format!("Prepare clipboard PNG: {error}"))?
        };
        let dib = global_data(&dib_24(img)?).map_err(|error| format!("Prepare CF_DIB: {error}"))?;
        let dib_v5 =
            global_data(&dib_v5(img)?).map_err(|error| format!("Prepare CF_DIBV5: {error}"))?;
        let png_format =
            png_format().map_err(|error| format!("Register clipboard PNG: {error}"))?;

        let session = ClipboardSession::open(&self.owner)
            .map_err(|error| format!("OpenClipboard: {error}"))?;
        session
            .empty()
            .map_err(|error| format!("EmptyClipboard: {error}"))?;
        if let Err(error) = session
            .write(png_format, png)
            .map_err(|e| format!("Set clipboard PNG: {e}"))
            .and_then(|()| {
                session
                    .write(CF_DIB, dib)
                    .map_err(|e| format!("Set clipboard CF_DIB: {e}"))
            })
            .and_then(|()| {
                session
                    .write(CF_DIBV5, dib_v5)
                    .map_err(|e| format!("Set clipboard CF_DIBV5: {e}"))
            })
        {
            return Err(match session.empty() {
                Ok(()) => error,
                Err(cleanup) => format!("{error}. Clearing partial clipboard failed: {cleanup}"),
            });
        }
        Ok(())
    }
}

fn png_format() -> Result<u32> {
    // SAFETY: The registered format name is static, NUL-terminated UTF-16.
    let format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    if format == 0 {
        Err(Error::from_thread())
    } else {
        Ok(format)
    }
}

fn global_data(bytes: &[u8]) -> Result<Owned<HGLOBAL>> {
    // SAFETY: GlobalAlloc returns a fresh movable allocation owned by the caller.
    let memory = unsafe { Owned::new(GlobalAlloc(GMEM_MOVEABLE, bytes.len())?) };
    // SAFETY: The owned handle is live and has not been published to the clipboard.
    let destination = unsafe { GlobalLock(*memory) }.cast::<u8>();
    if destination.is_null() {
        return Err(Error::from_thread());
    }
    // SAFETY: The locked region has at least bytes.len() writable bytes and does not overlap bytes.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), destination, bytes.len()) };
    unlock(*memory)?;
    Ok(memory)
}

fn unlock(memory: HGLOBAL) -> Result<()> {
    // SAFETY: Callers hold exactly one lock on this live movable memory block.
    let result = unsafe {
        SetLastError(ERROR_SUCCESS);
        GlobalUnlock(memory)
    };
    match result {
        // GlobalUnlock returns FALSE and NO_ERROR when it releases the final lock.
        Err(error) if error.code().is_err() => Err(error),
        _ => Ok(()),
    }
}

struct ClipboardSession;

impl ClipboardSession {
    fn open(owner: &OwnedHwnd) -> Result<Self> {
        let hwnd = owner
            .as_raw()
            .ok_or_else(|| Error::from_hresult(ERROR_INVALID_WINDOW_HANDLE.to_hresult()))?;
        Self::open_hwnd(hwnd)
    }

    fn open_hwnd(hwnd: windows::Win32::Foundation::HWND) -> Result<Self> {
        if hwnd.0.is_null() {
            return Err(Error::from_hresult(
                ERROR_INVALID_WINDOW_HANDLE.to_hresult(),
            ));
        }
        // SAFETY: The owner is a live window on the calling UI thread.
        unsafe { OpenClipboard(Some(hwnd)) }?;
        Ok(Self)
    }

    fn empty(&self) -> Result<()> {
        // SAFETY: This guard owns the open clipboard on the calling thread.
        unsafe { EmptyClipboard() }
    }

    fn write(&self, format: u32, data: Owned<HGLOBAL>) -> Result<()> {
        let memory = *data;
        // SAFETY: The guard owns the open clipboard. The populated movable block is unlocked,
        // and ownership transfers to Windows only if SetClipboardData succeeds.
        unsafe { SetClipboardData(format, Some(HANDLE(memory.0))) }?;
        mem::forget(data);
        Ok(())
    }
}

impl Drop for ClipboardSession {
    fn drop(&mut self) {
        // SAFETY: Every successful OpenClipboard on this thread creates exactly one guard.
        let _ = unsafe { CloseClipboard() };
    }
}

fn dib_24(image: &CpuImage) -> std::result::Result<Vec<u8>, String> {
    let (Ok(width), Ok(height)) = (i32::try_from(image.size.w), i32::try_from(image.size.h)) else {
        return Err("CF_DIB dimensions exceed the signed Win32 bitmap range".into());
    };
    if image.size.is_empty() {
        return Err("Cannot copy an empty image".into());
    }
    let raw_row = (image.size.w as usize)
        .checked_mul(3)
        .ok_or("CF_DIB row width overflow")?;
    let dst_stride = raw_row
        .checked_add(3)
        .map(|n| n & !3)
        .ok_or("CF_DIB stride overflow")?;
    let pad = dst_stride - raw_row;
    let size_image = dst_stride
        .checked_mul(image.size.h as usize)
        .and_then(|len| u32::try_from(len).ok())
        .ok_or("CF_DIB pixel data exceeds the bitmap size field")?;
    let packed = image
        .crop(&ScreenRect::new(0, 0, image.size.w, image.size.h))
        .map_err(|error| format!("Read clipboard image pixels: {error}"))?;

    let mut header = [0u8; DIB_HEADER_BYTES];
    header[0..4].copy_from_slice(&(DIB_HEADER_BYTES as u32).to_le_bytes());
    header[4..8].copy_from_slice(&width.to_le_bytes());
    header[8..12].copy_from_slice(&height.to_le_bytes());
    header[12..14].copy_from_slice(&1u16.to_le_bytes());
    header[14..16].copy_from_slice(&24u16.to_le_bytes());
    header[16..20].copy_from_slice(&BI_RGB.0.to_le_bytes());
    header[20..24].copy_from_slice(&size_image.to_le_bytes());

    let len = DIB_HEADER_BYTES
        .checked_add(size_image as usize)
        .ok_or("CF_DIB payload size overflow")?;
    let mut dib = Vec::new();
    dib.try_reserve_exact(len)
        .map_err(|error| format!("Allocate CF_DIB bitmap: {error}"))?;
    dib.extend_from_slice(&header);
    // Positive height encodes bottom-up 24-bit BGR rows with 4-byte alignment and no alpha byte.
    for row in packed.data.chunks(packed.stride).rev() {
        for &[b, g, r, _] in row.as_chunks::<4>().0 {
            dib.extend_from_slice(&[b, g, r]);
        }
        dib.resize(dib.len() + pad, 0);
    }
    Ok(dib)
}

fn dib_v5(image: &CpuImage) -> std::result::Result<Vec<u8>, String> {
    let (Ok(width), Ok(height)) = (i32::try_from(image.size.w), i32::try_from(image.size.h)) else {
        return Err("CF_DIBV5 dimensions exceed the signed Win32 bitmap range".into());
    };
    if image.size.is_empty() {
        return Err("Cannot copy an empty image".into());
    }
    let size_image = image
        .size
        .area()
        .checked_mul(4)
        .and_then(|len| u32::try_from(len).ok())
        .ok_or("CF_DIBV5 pixel data exceeds the bitmap size field")?;
    let packed = image
        .crop(&ScreenRect::new(0, 0, image.size.w, image.size.h))
        .map_err(|error| format!("Read clipboard image pixels: {error}"))?;
    let mut header = [0u8; V5_HEADER_BYTES];
    header[0..4].copy_from_slice(&(V5_HEADER_BYTES as u32).to_le_bytes());
    header[4..8].copy_from_slice(&width.to_le_bytes());
    header[8..12].copy_from_slice(&height.to_le_bytes());
    header[12..14].copy_from_slice(&1u16.to_le_bytes());
    header[14..16].copy_from_slice(&32u16.to_le_bytes());
    header[16..20].copy_from_slice(&BI_BITFIELDS.0.to_le_bytes());
    header[20..24].copy_from_slice(&size_image.to_le_bytes());
    header[40..44].copy_from_slice(&0x00ff_0000u32.to_le_bytes()); // Red
    header[44..48].copy_from_slice(&0x0000_ff00u32.to_le_bytes()); // Green
    header[48..52].copy_from_slice(&0x0000_00ffu32.to_le_bytes()); // Blue
    header[56..60].copy_from_slice(&LCS_SRGB.to_le_bytes());
    header[108..112].copy_from_slice(&(LCS_GM_IMAGES as u32).to_le_bytes());

    let len = V5_HEADER_BYTES
        .checked_add(size_image as usize)
        .ok_or("CF_DIBV5 payload size overflow")?;
    let mut dib = Vec::new();
    dib.try_reserve_exact(len)
        .map_err(|error| format!("Allocate clipboard bitmap: {error}"))?;
    dib.extend_from_slice(&header);
    // Positive height encodes bottom-up rows. The alpha mask stays zero, and
    // readers that use the unused high byte still see fully opaque pixels.
    for row in packed.data.chunks(packed.stride).rev() {
        for &[b, g, r, _] in row.as_chunks::<4>().0 {
            dib.extend_from_slice(&[b, g, r, 255]);
        }
    }
    Ok(dib)
}

#[cfg(test)]
mod tests {
    use pinlet_core::geometry::PhysSize;
    use windows::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{
            DataExchange::GetClipboardData,
            Memory::{GlobalFlags, GlobalSize},
        },
        UI::WindowsAndMessaging::{WINDOW_EX_STYLE, WNDCLASS_STYLES, WS_POPUP},
    };

    use super::*;
    use crate::win_util::wndclass::{WindowClass, WindowOptions, WindowProcedure};

    fn sample() -> CpuImage {
        CpuImage {
            size: PhysSize::new(2, 2),
            stride: 12,
            data: vec![
                1, 2, 3, 0, 4, 5, 6, 127, 99, 99, 99, 99, 7, 8, 9, 1, 10, 11, 12, 255,
            ],
        }
    }

    #[test]
    fn dib_24_writes_bottom_up_opaque_bgr_with_four_byte_row_padding() {
        let dib = dib_24(&sample()).unwrap();
        let field = |offset| u32::from_le_bytes(dib[offset..offset + 4].try_into().unwrap());
        assert_eq!(field(0), 40);
        assert_eq!(field(4), 2);
        assert_eq!(field(8), 2);
        assert_eq!(field(12), (24 << 16) | 1);
        assert_eq!(field(16), BI_RGB.0);
        assert_eq!(field(20), 16);
        assert_eq!(
            &dib[40..],
            &[7, 8, 9, 10, 11, 12, 0, 0, 1, 2, 3, 4, 5, 6, 0, 0]
        );
    }

    #[test]
    fn dib_v5_writes_bottom_up_opaque_pixels_without_padding() {
        let dib = dib_v5(&sample()).unwrap();
        let field = |offset| u32::from_le_bytes(dib[offset..offset + 4].try_into().unwrap());
        assert_eq!(field(0), 124);
        assert_eq!(field(4), 2);
        assert_eq!(field(8), 2);
        assert_eq!(field(12), (32 << 16) | 1);
        assert_eq!(field(16), BI_BITFIELDS.0);
        assert_eq!(field(20), 16);
        assert_eq!(field(40), 0x00ff_0000);
        assert_eq!(field(44), 0x0000_ff00);
        assert_eq!(field(48), 0x0000_00ff);
        assert_eq!(field(52), 0);
        assert_eq!(field(56), LCS_SRGB);
        assert_eq!(
            &dib[124..],
            &[7, 8, 9, 255, 10, 11, 12, 255, 1, 2, 3, 255, 4, 5, 6, 255]
        );
    }

    #[test]
    fn dib_v5_rejects_invalid_layout_and_out_of_range_size() {
        for image in [
            CpuImage {
                size: PhysSize::new(0, 2),
                ..sample()
            },
            CpuImage {
                size: PhysSize::new(u32::MAX, 2),
                ..sample()
            },
            CpuImage {
                size: PhysSize::new(65_536, 65_536),
                ..sample()
            },
            CpuImage {
                stride: 7,
                ..sample()
            },
            CpuImage {
                data: vec![0; 19],
                ..sample()
            },
        ] {
            assert!(dib_v5(&image).is_err());
        }
    }

    #[test]
    fn movable_clipboard_buffers_preserve_payloads_and_are_unlocked() -> Result<()> {
        let image = sample();
        for bytes in [dib_v5(&image).unwrap(), encode_opaque_png(&image).unwrap()] {
            let memory = global_data(&bytes)?;
            // SAFETY: The test still owns the live movable block.
            let flags = unsafe { GlobalFlags(*memory) };
            assert_eq!(flags & 0xff, 0, "global-memory lock count");
            assert!(global_matches(*memory, &bytes)?);
        }
        Ok(())
    }

    struct ClipboardWindow;

    impl WindowProcedure for ClipboardWindow {
        fn message(&mut self, _: HWND, _: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
            None
        }
    }

    #[test]
    #[ignore = "writes a fixture to the Windows session's clipboard"]
    fn native_clipboard_smoke() -> Result<()> {
        static CLASS: WindowClass = WindowClass::new("Pinlet.Clipboard.Test", WNDCLASS_STYLES(0));
        let owner = Rc::new(CLASS.create(
            WindowOptions {
                title: "",
                frame: ScreenRect::default(),
                style: WS_POPUP,
                extended_style: WINDOW_EX_STYLE(0),
                owner: None,
            },
            ClipboardWindow,
        )?);
        let image = sample();
        WindowsClipboard::new(Rc::clone(&owner))
            .set_image(&image)
            .unwrap();

        let reader = ClipboardSession::open(&owner)?;
        assert_clipboard_payload(&reader, CF_DIB, &dib_24(&image).unwrap())?;
        assert_clipboard_payload(&reader, CF_DIBV5, &dib_v5(&image).unwrap())?;
        assert_clipboard_payload(&reader, png_format()?, &encode_opaque_png(&image).unwrap())?;
        println!(
            "CF_DIB, CF_DIBV5 and RGB PNG matched the prepared payloads in one clipboard read"
        );
        Ok(())
    }

    fn assert_clipboard_payload(_: &ClipboardSession, format: u32, expected: &[u8]) -> Result<()> {
        // SAFETY: A session is open and these formats contain clipboard-owned movable blocks.
        let handle = HGLOBAL(unsafe { GetClipboardData(format) }?.0);
        assert!(
            global_matches(handle, expected)?,
            "clipboard format {format} changed the payload"
        );
        Ok(())
    }

    fn global_matches(handle: HGLOBAL, expected: &[u8]) -> Result<bool> {
        // SAFETY: The requested clipboard data is live and length-checked before reading.
        let matches = unsafe {
            assert!(GlobalSize(handle) >= expected.len());
            let data = GlobalLock(handle).cast::<u8>();
            assert!(!data.is_null());
            std::slice::from_raw_parts(data, expected.len()) == expected
        };
        unlock(handle)?;
        Ok(matches)
    }
}
