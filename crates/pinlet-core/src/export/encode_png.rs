use crate::{error::ExportError, geometry::PhysSize, image::CpuImage};

/// Encodes the image as a PNG with straight RGBA8 channels.
pub fn encode_png(image: &CpuImage) -> Result<Vec<u8>, ExportError> {
    encode(image, png::ColorType::Rgba)
}

/// Encodes the image's RGB channels as a PNG without an alpha channel.
pub fn encode_opaque_png(image: &CpuImage) -> Result<Vec<u8>, ExportError> {
    encode(image, png::ColorType::Rgb)
}

/// Reads the RGBA8 PNG format written to the snapshot cache.
pub fn decode_snapshot_png(
    input: impl std::io::Read,
    size: PhysSize,
) -> Result<CpuImage, ExportError> {
    let mut reader = png::Decoder::new(input).read_info()?;
    let info = reader.info();
    if PhysSize::new(info.width, info.height) != size
        || reader.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight)
    {
        return Err(ExportError::InvalidSnapshotPng);
    }
    let mut image = CpuImage::new_zeroed(size);
    if image.size != size || image.size.is_empty() {
        return Err(ExportError::InvalidSnapshotPng);
    }
    reader.next_frame(&mut image.data)?;
    reader.finish()?;
    for pixel in image.data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(image)
}

/// Decodes a WebView preview bounded by the requested raster dimensions.
pub fn decode_web_preview_png(
    input: impl std::io::Read,
    size: PhysSize,
) -> Result<CpuImage, ExportError> {
    let mut reader = png::Decoder::new(input).read_info()?;
    let info = reader.info();
    let actual = PhysSize::new(info.width, info.height);
    // The runtime converts logical bounds to device pixels with its own rounding.
    if actual.w.abs_diff(size.w) > 1
        || actual.h.abs_diff(size.h) > 1
        || actual.area() > crate::web::portal::MAX_PORTAL_PIXELS
    {
        return Err(ExportError::InvalidSnapshotPng);
    }
    if !matches!(
        reader.output_color_type(),
        (
            png::ColorType::Rgb | png::ColorType::Rgba,
            png::BitDepth::Eight
        )
    ) {
        return Err(ExportError::InvalidSnapshotPng);
    }
    let mut image = CpuImage::new_zeroed(actual);
    if image.size != actual || actual.is_empty() {
        return Err(ExportError::InvalidSnapshotPng);
    }
    let frame = reader.next_frame(&mut image.data)?;
    reader.finish()?;
    if frame.color_type == png::ColorType::Rgb {
        // Expand in reverse so the packed source remains readable until its pixel is consumed.
        for index in (0..actual.area() as usize).rev() {
            let offset = index * 3;
            let pixel = [
                image.data[offset + 2],
                image.data[offset + 1],
                image.data[offset],
                255,
            ];
            image.data[index * 4..index * 4 + 4].copy_from_slice(&pixel);
        }
    } else {
        for pixel in image.data.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    }
    Ok(image)
}

fn encode(image: &CpuImage, color: png::ColorType) -> Result<Vec<u8>, ExportError> {
    if image.size.is_empty() {
        return Err(ExportError::EmptyImage);
    }
    let mut pixels = image.try_to_rgba8()?;
    if color == png::ColorType::Rgb {
        let count = pixels.len() / 4;
        for index in 0..count {
            let rgba_offset = index * 4;
            pixels.copy_within(rgba_offset..rgba_offset + 3, index * 3);
        }
        pixels.truncate(count * 3);
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, image.size.w, image.size.h);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use crate::{error::CoreError, geometry::PhysSize};

    use super::*;

    #[test]
    fn png_round_trip_preserves_dimensions_bgra_order_and_alpha() {
        let image = CpuImage {
            size: PhysSize::new(2, 2),
            stride: 12,
            data: vec![
                11, 22, 33, 0, 44, 55, 66, 127, 99, 99, 99, 99, 77, 88, 99, 1, 12, 34, 56, 255,
            ],
        };
        let bytes = encode_png(&image).unwrap();
        let restored = decode_snapshot_png(Cursor::new(&bytes), image.size).unwrap();
        assert_eq!(restored.size, image.size);
        assert_eq!(restored.to_rgba8(), image.to_rgba8());
        assert!(matches!(
            decode_snapshot_png(Cursor::new(&bytes), PhysSize::new(2, 1)),
            Err(ExportError::InvalidSnapshotPng)
        ));
        let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
        let mut decoded = vec![0; reader.output_buffer_size()];
        let output = reader.next_frame(&mut decoded).unwrap();
        assert_eq!((output.width, output.height), (2, 2));
        assert_eq!(output.color_type, png::ColorType::Rgba);
        assert_eq!(output.bit_depth, png::BitDepth::Eight);
        assert_eq!(
            &decoded[..output.buffer_size()],
            [33, 22, 11, 0, 66, 55, 44, 127, 99, 88, 77, 1, 56, 34, 12, 255]
        );
    }

    #[test]
    fn rejects_empty_and_invalid_images() {
        let empty = CpuImage::new_zeroed(PhysSize::new(0, 1));
        assert!(matches!(encode_png(&empty), Err(ExportError::EmptyImage)));
        let incomplete = CpuImage {
            size: PhysSize::new(1, 1),
            stride: 4,
            data: vec![0; 3],
        };
        assert!(matches!(
            encode_png(&incomplete),
            Err(ExportError::Image(CoreError::InvalidImageLayout))
        ));
    }

    #[test]
    fn snapshot_decoder_rejects_a_truncated_png_even_after_the_pixels() {
        let image = CpuImage::new_zeroed(PhysSize::new(2, 2));
        let bytes = encode_png(&image).unwrap();
        assert!(decode_snapshot_png(Cursor::new(&bytes[..bytes.len() - 12]), image.size).is_err());
    }

    #[test]
    fn opaque_png_keeps_rgb_from_padded_rows_and_drops_alpha() {
        let image = CpuImage {
            size: PhysSize::new(2, 2),
            stride: 12,
            data: vec![
                1, 2, 3, 0, 4, 5, 6, 127, 99, 99, 99, 99, 7, 8, 9, 1, 10, 11, 12, 255,
            ],
        };
        let bytes = encode_opaque_png(&image).unwrap();
        let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
        let mut decoded = vec![0; reader.output_buffer_size()];
        let output = reader.next_frame(&mut decoded).unwrap();
        assert_eq!((output.width, output.height), (2, 2));
        assert_eq!(output.color_type, png::ColorType::Rgb);
        assert_eq!(
            &decoded[..output.buffer_size()],
            &[3, 2, 1, 6, 5, 4, 9, 8, 7, 12, 11, 10]
        );
    }
}
