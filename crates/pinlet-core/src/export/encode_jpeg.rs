use jpeg_encoder::{ColorType, Encoder};

use crate::{config::clamp_jpeg_quality, error::ExportError, image::CpuImage};

/// Encodes RGB color channels as JPEG. The source alpha is discarded.
pub fn encode_jpeg(image: &CpuImage, quality: u8) -> Result<Vec<u8>, ExportError> {
    if image.size.is_empty() {
        return Err(ExportError::EmptyImage);
    }
    let (Ok(width), Ok(height)) = (u16::try_from(image.size.w), u16::try_from(image.size.h)) else {
        return Err(ExportError::JpegDimensions {
            w: image.size.w,
            h: image.size.h,
        });
    };
    let rgba = image.try_to_rgba8()?;
    let mut bytes = Vec::new();
    Encoder::new(&mut bytes, clamp_jpeg_quality(quality)).encode(
        &rgba,
        width,
        height,
        ColorType::Rgba,
    )?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use crate::{error::CoreError, geometry::PhysSize};

    use super::*;

    #[test]
    fn jpeg_encodes_rgb_without_alpha_and_writes_the_expected_frame_size() {
        let image = CpuImage {
            size: PhysSize::new(2, 1),
            stride: 12,
            data: vec![3, 2, 245, 0, 230, 50, 1, 255, 99, 99, 99, 99],
        };
        let bytes = encode_jpeg(&image, 90).unwrap();
        let mut expected = Vec::new();
        Encoder::new(&mut expected, 90)
            .encode(&[245, 2, 3, 1, 50, 230], 2, 1, ColorType::Rgb)
            .unwrap();
        assert_eq!(bytes, expected);
        assert!(bytes.starts_with(&[0xff, 0xd8]));
        assert!(bytes.ends_with(&[0xff, 0xd9]));
        let frame_header = bytes
            .windows(9)
            .find(|segment| segment.starts_with(&[0xff, 0xc0]))
            .unwrap();
        assert_eq!(u16::from_be_bytes([frame_header[5], frame_header[6]]), 1);
        assert_eq!(u16::from_be_bytes([frame_header[7], frame_header[8]]), 2);
    }

    #[test]
    fn clamps_quality_and_rejects_invalid_dimensions_or_buffer() {
        let image = CpuImage::new_zeroed(PhysSize::new(1, 1));
        assert_eq!(
            encode_jpeg(&image, 0).unwrap(),
            encode_jpeg(&image, 50).unwrap()
        );
        assert_eq!(
            encode_jpeg(&image, 255).unwrap(),
            encode_jpeg(&image, 100).unwrap()
        );
        let empty = CpuImage::new_zeroed(PhysSize::new(1, 0));
        assert!(matches!(
            encode_jpeg(&empty, 90),
            Err(ExportError::EmptyImage)
        ));
        let oversized = CpuImage {
            size: PhysSize::new(65536, 1),
            stride: 0,
            data: Vec::new(),
        };
        assert!(matches!(
            encode_jpeg(&oversized, 90),
            Err(ExportError::JpegDimensions { w: 65536, h: 1 })
        ));
        let malformed = CpuImage { stride: 1, ..image };
        assert!(matches!(
            encode_jpeg(&malformed, 90),
            Err(ExportError::Image(CoreError::InvalidImageLayout))
        ));
    }
}
