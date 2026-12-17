use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

struct DecodedFrame {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    and_mask_corners: Option<[bool; 4]>,
}

impl DecodedFrame {
    fn alpha_at(&self, x: u32, y: u32) -> u8 {
        let index = ((y * self.width + x) * 4 + 3) as usize;
        self.rgba[index]
    }

    fn corner_alphas(&self) -> [u8; 4] {
        let last_x = self.width - 1;
        let last_y = self.height - 1;
        [
            self.alpha_at(0, 0),
            self.alpha_at(last_x, 0),
            self.alpha_at(0, last_y),
            self.alpha_at(last_x, last_y),
        ]
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("pinlet-core should live under <repo>/crates/pinlet-core")
        .to_path_buf()
}

fn decode_png_rgba(bytes: &[u8]) -> DecodedFrame {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().expect("valid PNG header");
    let mut buffer = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).expect("valid PNG frame");
    assert_eq!(
        info.color_type,
        png::ColorType::Rgba,
        "decoded PNG must be RGBA"
    );
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    buffer.truncate(info.buffer_size());
    DecodedFrame {
        width: info.width,
        height: info.height,
        rgba: buffer,
        and_mask_corners: None,
    }
}

fn decode_bmp_dib_rgba(bytes: &[u8], expected_w: u32, expected_h: u32) -> DecodedFrame {
    assert!(bytes.len() >= 40, "BITMAPINFOHEADER truncated");
    let header_size = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
    let width = i32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let height_doubled = i32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let planes = u16::from_le_bytes(bytes[12..14].try_into().unwrap());
    let bit_count = u16::from_le_bytes(bytes[14..16].try_into().unwrap());
    let compression = u32::from_le_bytes(bytes[16..20].try_into().unwrap());

    assert_eq!(header_size, 40, "expected BITMAPINFOHEADER");
    assert_eq!(width as u32, expected_w);
    assert_eq!(
        (height_doubled / 2) as u32,
        expected_h,
        "ICO DIB height must equal 2 * frame height (XOR + AND masks)"
    );
    assert_eq!(planes, 1);
    assert_eq!(bit_count, 32, "expected 32-bit BGRA ICO frame");
    assert_eq!(compression, 0, "expected uncompressed BI_RGB DIB");

    let w = expected_w as usize;
    let h = expected_h as usize;
    let xor_len = w * h * 4;
    let and_stride = w.div_ceil(32) * 4;
    let and_len = and_stride * h;
    assert!(
        bytes.len() >= 40 + xor_len + and_len,
        "ICO DIB payload too short for XOR + AND masks"
    );

    let xor_data = &bytes[40..40 + xor_len];
    let and_data = &bytes[40 + xor_len..40 + xor_len + and_len];

    // DIB rows are stored bottom-up in BGRA order.
    let mut rgba = vec![0u8; xor_len];
    for y in 0..h {
        let src_row = (h - 1 - y) * w * 4;
        let dst_row = y * w * 4;
        for x in 0..w {
            let s = src_row + x * 4;
            let d = dst_row + x * 4;
            rgba[d] = xor_data[s + 2];
            rgba[d + 1] = xor_data[s + 1];
            rgba[d + 2] = xor_data[s];
            rgba[d + 3] = xor_data[s + 3];
        }
    }

    let and_bit_transparent = |x: usize, y: usize| -> bool {
        let row = (h - 1 - y) * and_stride;
        let byte = and_data[row + (x >> 3)];
        (byte & (0x80 >> (x & 7))) != 0
    };
    let and_corners = [
        and_bit_transparent(0, 0),
        and_bit_transparent(w - 1, 0),
        and_bit_transparent(0, h - 1),
        and_bit_transparent(w - 1, h - 1),
    ];

    DecodedFrame {
        width: expected_w,
        height: expected_h,
        rgba,
        and_mask_corners: Some(and_corners),
    }
}

fn parse_ico(path: &Path) -> Vec<DecodedFrame> {
    let data = fs::read(path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    assert!(data.len() >= 6, "ICO header truncated");
    let reserved = u16::from_le_bytes(data[0..2].try_into().unwrap());
    let resource_type = u16::from_le_bytes(data[2..4].try_into().unwrap());
    let count = u16::from_le_bytes(data[4..6].try_into().unwrap()) as usize;
    assert_eq!(reserved, 0, "ICO reserved field must be 0");
    assert_eq!(resource_type, 1, "ICO type must be 1 (icon)");
    assert!(count > 0, "ICO must contain at least one frame");

    let mut frames = Vec::with_capacity(count);
    for i in 0..count {
        let entry = &data[6 + i * 16..6 + (i + 1) * 16];
        let w = if entry[0] == 0 {
            256
        } else {
            u32::from(entry[0])
        };
        let h = if entry[1] == 0 {
            256
        } else {
            u32::from(entry[1])
        };
        let bpp = u16::from_le_bytes(entry[6..8].try_into().unwrap());
        let size = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        assert_eq!(bpp, 32, "ICO frame {w}x{h} should be 32-bit");
        let payload = &data[offset..offset + size];

        let frame = if payload.starts_with(PNG_SIGNATURE) {
            let decoded = decode_png_rgba(payload);
            assert_eq!((decoded.width, decoded.height), (w, h));
            decoded
        } else {
            decode_bmp_dib_rgba(payload, w, h)
        };
        frames.push(frame);
    }
    frames
}

fn assert_ico_frames(rel_path: &str, expected_sizes: &[u32]) {
    let path = repo_root().join(rel_path);
    let frames = parse_ico(&path);
    let actual_sizes: Vec<(u32, u32)> = frames.iter().map(|f| (f.width, f.height)).collect();
    let expected_pairs: Vec<(u32, u32)> = expected_sizes.iter().map(|&s| (s, s)).collect();
    assert_eq!(
        actual_sizes, expected_pairs,
        "{rel_path} frame dimensions mismatch"
    );

    for frame in &frames {
        assert_eq!(
            frame.corner_alphas(),
            [0, 0, 0, 0],
            "{rel_path} {}x{} corners must be fully transparent (alpha == 0)",
            frame.width,
            frame.height,
        );
        if let Some(and_corners) = frame.and_mask_corners {
            assert_eq!(
                and_corners,
                [true, true, true, true],
                "{rel_path} {}x{} AND mask corners must be marked transparent",
                frame.width,
                frame.height,
            );
        }
        let center_alpha = frame.alpha_at(frame.width / 2, frame.height / 2);
        assert!(
            center_alpha > 200,
            "{rel_path} {}x{} center pixel should be opaque (got alpha={center_alpha})",
            frame.width,
            frame.height,
        );
    }
}

#[test]
fn app_ico_contains_full_multisize_frames_with_transparent_corners() {
    assert_ico_frames("assets/icons/app.ico", &[16, 24, 32, 48, 64, 256]);
}

#[test]
fn tray_icos_contain_dpi_frames_with_transparent_corners() {
    assert_ico_frames("assets/icons/tray.ico", &[16, 20, 24, 32, 48]);
    assert_ico_frames("assets/icons/tray@2x.ico", &[32, 40, 48, 64, 96]);
}

#[test]
fn master_png_is_archived_and_has_transparent_corners() {
    let root = repo_root();
    let master_bytes =
        fs::read(root.join("assets/pinlet_icon.png")).expect("assets/pinlet_icon.png must exist");
    let app_png_bytes =
        fs::read(root.join("assets/icons/app.png")).expect("assets/icons/app.png must exist");
    assert_eq!(
        master_bytes, app_png_bytes,
        "assets/icons/app.png should stay in sync with assets/pinlet_icon.png"
    );

    let frame = decode_png_rgba(&master_bytes);
    assert_eq!((frame.width, frame.height), (256, 256));
    assert_eq!(frame.corner_alphas(), [0, 0, 0, 0]);
    assert!(frame.alpha_at(frame.width / 2, frame.height / 2) > 200);
}
