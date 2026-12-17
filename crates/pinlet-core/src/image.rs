use crate::geometry::{PhysSize, ScreenRect};

pub use crate::error::CoreError;

const BYTES_PER_PIXEL: usize = 4;

/// CPU-side image in top-down BGRA8 with straight alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CpuImage {
    pub size: PhysSize,
    pub stride: usize,
    pub data: Vec<u8>,
}

impl CpuImage {
    /// Allocates a tightly packed, zero-filled image.
    /// Returns an empty image if the requested buffer cannot be allocated.
    pub fn new_zeroed(size: PhysSize) -> Self {
        Self::try_new_zeroed(size).unwrap_or_else(|_| Self {
            size: PhysSize::default(),
            stride: 0,
            data: Vec::new(),
        })
    }

    /// Copies a rectangle in image-local physical pixels into a packed BGRA image.
    pub fn crop(&self, r: &ScreenRect) -> Result<CpuImage, CoreError> {
        if !ScreenRect::new(0, 0, self.size.w, self.size.h).contains_rect(r) {
            return Err(CoreError::CropOutOfBounds);
        }
        self.checked_row_bytes()?;

        let size = r.size();
        let stride = row_bytes(size.w)?;
        let mut data = reserve_buffer(stride, size.h)?;
        if !size.is_empty() {
            let left = r.x as usize * BYTES_PER_PIXEL;
            let top = r.y as usize;
            for row in top..top + size.h as usize {
                let start = row * self.stride + left;
                data.extend_from_slice(&self.data[start..start + stride]);
            }
        }
        Ok(Self { size, stride, data })
    }

    /// Returns packed RGBA8 with straight alpha, or an empty buffer for invalid image data.
    pub fn to_rgba8(&self) -> Vec<u8> {
        self.try_to_rgba8().unwrap_or_default()
    }

    pub(crate) fn try_to_rgba8(&self) -> Result<Vec<u8>, CoreError> {
        if self.size.is_empty() {
            return Ok(Vec::new());
        }
        let row_bytes = self.checked_row_bytes()?;
        let mut rgba = reserve_buffer(row_bytes, self.size.h)?;

        for row in 0..self.size.h as usize {
            let start = row * self.stride;
            let (pixels, _) = self.data[start..start + row_bytes].as_chunks::<BYTES_PER_PIXEL>();
            for &[blue, green, red, alpha] in pixels {
                rgba.extend_from_slice(&[red, green, blue, alpha]);
            }
        }
        Ok(rgba)
    }

    fn try_new_zeroed(size: PhysSize) -> Result<Self, CoreError> {
        let stride = row_bytes(size.w)?;
        let mut data = reserve_buffer(stride, size.h)?;
        data.resize(stride * size.h as usize, 0);
        Ok(Self { size, stride, data })
    }

    fn checked_row_bytes(&self) -> Result<usize, CoreError> {
        let packed = row_bytes(self.size.w)?;
        if !self.size.is_empty() {
            let last_row = (self.size.h - 1) as usize;
            let required = last_row
                .checked_mul(self.stride)
                .and_then(|offset| offset.checked_add(packed))
                .ok_or(CoreError::ImageSizeOverflow)?;
            if self.stride < packed || self.data.len() < required {
                return Err(CoreError::InvalidImageLayout);
            }
        }
        Ok(packed)
    }
}

fn row_bytes(width: u32) -> Result<usize, CoreError> {
    (width as usize)
        .checked_mul(BYTES_PER_PIXEL)
        .ok_or(CoreError::ImageSizeOverflow)
}

fn reserve_buffer(stride: usize, height: u32) -> Result<Vec<u8>, CoreError> {
    let bytes = stride
        .checked_mul(height as usize)
        .ok_or(CoreError::ImageSizeOverflow)?;
    let mut data = Vec::new();
    data.try_reserve_exact(bytes)
        .map_err(|_| CoreError::ImageAllocationFailed)?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use crate::geometry::PhysPoint;

    use super::*;

    #[test]
    fn zeroed_image_has_packed_bgra_rows() {
        let image = CpuImage::new_zeroed(PhysSize::new(3, 2));
        assert_eq!(image.size, PhysSize::new(3, 2));
        assert_eq!(image.stride, 12);
        assert_eq!(image.data, vec![0; 24]);
    }

    #[test]
    fn padded_stride_and_straight_alpha_are_preserved() {
        let image = CpuImage {
            size: PhysSize::new(2, 2),
            stride: 12,
            data: vec![
                11, 22, 33, 0, 44, 55, 66, 127, 99, 99, 99, 99, 77, 88, 99, 1, 12, 34, 56, 255,
            ],
        };
        let crop = image.crop(&ScreenRect::new(1, 0, 1, 2)).unwrap();
        assert_eq!(crop.stride, 4);
        assert_eq!(crop.data, [44, 55, 66, 127, 12, 34, 56, 255]);
        assert_eq!(
            image.to_rgba8(),
            [33, 22, 11, 0, 66, 55, 44, 127, 99, 88, 77, 1, 56, 34, 12, 255]
        );
    }

    #[test]
    fn invalid_layout_and_out_of_bounds_crops_do_not_panic() {
        let size = PhysSize::new(2, 2);
        let image = CpuImage::new_zeroed(size);
        for rect in [ScreenRect::new(-1, 0, 1, 1), ScreenRect::new(1, 1, 2, 1)] {
            assert_eq!(image.crop(&rect).unwrap_err(), CoreError::CropOutOfBounds);
        }
        let empty = image.crop(&ScreenRect::new(2, 2, 0, 0)).unwrap();
        assert!(empty.data.is_empty());
        for malformed in [
            CpuImage {
                stride: 7,
                ..image.clone()
            },
            CpuImage {
                data: vec![0; 15],
                ..image.clone()
            },
        ] {
            assert_eq!(
                malformed.crop(&ScreenRect::new(0, 0, 1, 1)).unwrap_err(),
                CoreError::InvalidImageLayout
            );
            assert!(malformed.to_rgba8().is_empty());
        }
        let oversized = CpuImage::new_zeroed(PhysSize::new(u32::MAX, u32::MAX));
        assert!(oversized.size.is_empty());
        assert!(oversized.data.is_empty());
    }

    proptest! {
        #[test]
        fn negative_desktop_selections_crop_the_expected_pixels(
            w in 1u32..16,
            h in 1u32..16,
            padding in 0usize..8,
            a in any::<(u32, u32)>(),
            b in any::<(u32, u32)>(),
            ox in -4000i32..-100,
            oy in -2000i32..-100,
        ) {
            let stride = w as usize * 4 + padding;
            let data = (0..stride * h as usize).map(|byte| byte as u8).collect();
            let image = CpuImage { size: PhysSize::new(w, h), stride, data };
            let ax = a.0 % (w + 1);
            let ay = a.1 % (h + 1);
            let bx = b.0 % (w + 1);
            let by = b.1 % (h + 1);
            let desktop = ScreenRect::from_corners(
                PhysPoint { x: ox + ax as i32, y: oy + ay as i32 },
                PhysPoint { x: ox + bx as i32, y: oy + by as i32 },
            );
            let crop = image.crop(&desktop.to_local(PhysPoint { x: ox, y: oy })).unwrap();
            let mut expected = Vec::new();
            for y in ay.min(by)..ay.max(by) {
                for x in ax.min(bx)..ax.max(bx) {
                    let offset = y as usize * stride + x as usize * 4;
                    expected.extend_from_slice(&image.data[offset..offset + 4]);
                }
            }
            prop_assert_eq!(crop.size, PhysSize::new(ax.abs_diff(bx), ay.abs_diff(by)));
            prop_assert_eq!(crop.stride, ax.abs_diff(bx) as usize * 4);
            prop_assert_eq!(crop.data, expected);
        }
    }
}
