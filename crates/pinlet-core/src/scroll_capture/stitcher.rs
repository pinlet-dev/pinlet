//! Pure-Rust vertical image stitching state machine resistant to sticky headers and footers.

use crate::{geometry::PhysSize, image::CpuImage};

use super::matcher::{
    extract_band_features, find_downward_candidates, has_upward_match, is_stationary_band,
    verify_downward_candidates, BandFeatures, BYTES_PER_PIXEL,
};

/// Default upper bound for stitched long screenshots to guard against unbounded memory growth.
pub const DEFAULT_MAX_HEIGHT_PX: u32 = 20_000;

/// Top and bottom frame margin percentage skipped during feature matching (sticky header/footer).
const STICKY_MARGIN_PCT: u32 = 15;

/// Result of feeding one captured frame into [`ScrollStitcher`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StitchStatus {
    /// First valid frame initialized the stitched buffer.
    Initialized { total_height: u32 },
    /// Matched a downward scroll of `delta_y` pixels and appended the newly revealed rows.
    Appended { delta_y: u32, total_height: u32 },
    /// Frame did not move downward (stationary, reached bottom, or scrolled slightly upward).
    NoChange,
    /// Displacement exceeded the safe overlap band or content diverged; user should scroll back.
    LostOverlap,
    /// Stitched buffer has reached its configured height cap.
    MaxHeightReached { total_height: u32 },
    /// Frame was empty or its dimensions differed from the initialized frame size.
    DimensionMismatch,
}

/// Stateful vertical image stitcher for consecutive same-size 32-bit RGBA/BGRA frames.
#[derive(Clone, Debug)]
pub struct ScrollStitcher {
    max_height: u32,
    width: u32,
    frame_height: u32,
    safe_top: u32,
    safe_bottom: u32,
    match_width: u32,
    total_height: u32,
    frame_count: u32,
    /// Tightly packed top-down 4-byte-per-pixel stitched image buffer.
    buffer: Vec<u8>,
    /// Tightly packed copy of the last successfully accepted frame (`width * frame_height * 4`).
    last_frame: Vec<u8>,
    last_features: Option<BandFeatures>,
}

impl Default for ScrollStitcher {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_HEIGHT_PX)
    }
}

impl ScrollStitcher {
    /// Creates an empty stitcher capped at `max_height` pixels (clamped to at least 1).
    pub fn new(max_height: u32) -> Self {
        Self {
            max_height: max_height.max(1),
            width: 0,
            frame_height: 0,
            safe_top: 0,
            safe_bottom: 0,
            match_width: 0,
            total_height: 0,
            frame_count: 0,
            buffer: Vec::new(),
            last_frame: Vec::new(),
            last_features: None,
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn frame_height(&self) -> u32 {
        self.frame_height
    }

    pub fn total_height(&self) -> u32 {
        self.total_height
    }

    pub fn max_height(&self) -> u32 {
        self.max_height
    }

    pub fn frame_count(&self) -> u32 {
        self.frame_count
    }

    /// Feeds one `CpuImage` frame (BGRA8 or RGBA8) into the stitcher.
    pub fn push_frame(&mut self, frame: &CpuImage) -> StitchStatus {
        self.push_raw_frame(frame.size.w, frame.size.h, frame.stride, &frame.data)
    }

    /// Feeds a raw top-down 4-byte-per-pixel RGBA or BGRA frame into the stitcher.
    pub fn push_raw_frame(
        &mut self,
        width: u32,
        height: u32,
        stride: usize,
        data: &[u8],
    ) -> StitchStatus {
        let Some(row_bytes) = (width as usize).checked_mul(BYTES_PER_PIXEL) else {
            return StitchStatus::DimensionMismatch;
        };
        if width == 0 || height == 0 || stride < row_bytes {
            return StitchStatus::DimensionMismatch;
        }
        let Some(required) = (height as usize - 1)
            .checked_mul(stride)
            .and_then(|off| off.checked_add(row_bytes))
        else {
            return StitchStatus::DimensionMismatch;
        };
        if data.len() < required {
            return StitchStatus::DimensionMismatch;
        }

        if self.frame_count == 0 {
            return self.init_first_frame(width, height, stride, data, row_bytes);
        }
        if width != self.width || height != self.frame_height {
            return StitchStatus::DimensionMismatch;
        }
        if self.total_height >= self.max_height {
            return StitchStatus::MaxHeightReached {
                total_height: self.total_height,
            };
        }

        let packed = pack_frame(height, stride, row_bytes, data);
        self.stitch_next_frame(packed, row_bytes)
    }

    /// Returns a cloned snapshot of the current stitched image, or `None` if no frame was added.
    pub fn snapshot(&self) -> Option<CpuImage> {
        if self.width == 0 || self.total_height == 0 {
            return None;
        }
        Some(CpuImage {
            size: PhysSize::new(self.width, self.total_height),
            stride: self.width as usize * BYTES_PER_PIXEL,
            data: self.buffer.clone(),
        })
    }

    /// Consumes the stitcher and returns the stitched image without cloning the pixel buffer.
    pub fn into_image(self) -> Option<CpuImage> {
        if self.width == 0 || self.total_height == 0 {
            return None;
        }
        Some(CpuImage {
            size: PhysSize::new(self.width, self.total_height),
            stride: self.width as usize * BYTES_PER_PIXEL,
            data: self.buffer,
        })
    }

    /// Produces a proportionally scaled BGRA/RGBA preview thumbnail fitting inside `(max_w, max_h)`.
    pub fn build_preview_thumbnail(&self, max_w: u32, max_h: u32) -> Option<CpuImage> {
        if self.width == 0 || self.total_height == 0 || max_w == 0 || max_h == 0 {
            return None;
        }
        let scale_w = max_w as f64 / self.width as f64;
        let scale_h = max_h as f64 / self.total_height as f64;
        let scale = scale_w.min(scale_h).min(1.0);
        let dst_w = ((self.width as f64 * scale).round() as u32).clamp(1, max_w);
        let dst_h = ((self.total_height as f64 * scale).round() as u32).clamp(1, max_h);

        let src_w = self.width as usize;
        let src_h = self.total_height as usize;
        let src_stride = src_w * BYTES_PER_PIXEL;
        let dst_stride = dst_w as usize * BYTES_PER_PIXEL;
        let mut out = vec![0u8; dst_stride * dst_h as usize];

        for dy in 0..dst_h as usize {
            let sy0 = (dy * src_h) / dst_h as usize;
            let sy1 = (((dy + 1) * src_h) / dst_h as usize)
                .max(sy0 + 1)
                .min(src_h);
            let sy_mid = (sy0 + sy1 - 1) / 2;
            let row0 = &self.buffer[sy0 * src_stride..(sy0 + 1) * src_stride];
            let row1 = &self.buffer[sy_mid * src_stride..(sy_mid + 1) * src_stride];
            let dst_row = &mut out[dy * dst_stride..(dy + 1) * dst_stride];

            for dx in 0..dst_w as usize {
                let sx0 = (dx * src_w) / dst_w as usize;
                let sx1 = (((dx + 1) * src_w) / dst_w as usize)
                    .max(sx0 + 1)
                    .min(src_w);
                let sx_mid = (sx0 + sx1 - 1) / 2;
                let p00 = &row0[sx0 * 4..sx0 * 4 + 4];
                let p01 = &row0[sx_mid * 4..sx_mid * 4 + 4];
                let p10 = &row1[sx0 * 4..sx0 * 4 + 4];
                let p11 = &row1[sx_mid * 4..sx_mid * 4 + 4];
                let dst = &mut dst_row[dx * 4..dx * 4 + 4];
                for c in 0..3 {
                    let sum = u16::from(p00[c])
                        + u16::from(p01[c])
                        + u16::from(p10[c])
                        + u16::from(p11[c]);
                    dst[c] = (sum >> 2) as u8;
                }
                dst[3] = 255;
            }
        }

        Some(CpuImage {
            size: PhysSize::new(dst_w, dst_h),
            stride: dst_stride,
            data: out,
        })
    }

    fn init_first_frame(
        &mut self,
        width: u32,
        height: u32,
        stride: usize,
        data: &[u8],
        row_bytes: usize,
    ) -> StitchStatus {
        let initial_h = height.min(self.max_height);
        let packed = pack_frame(height, stride, row_bytes, data);
        let (safe_top, safe_bottom) = compute_safe_band(height);
        let match_width = compute_match_width(width);
        let features =
            extract_band_features(&packed, row_bytes, safe_top, safe_bottom, match_width);

        self.width = width;
        self.frame_height = height;
        self.safe_top = safe_top;
        self.safe_bottom = safe_bottom;
        self.match_width = match_width;
        self.total_height = initial_h;
        self.frame_count = 1;
        self.buffer.clear();
        self.buffer
            .extend_from_slice(&packed[..initial_h as usize * row_bytes]);
        self.last_frame = packed;
        self.last_features = Some(features);

        if self.total_height >= self.max_height {
            StitchStatus::MaxHeightReached {
                total_height: self.total_height,
            }
        } else {
            StitchStatus::Initialized {
                total_height: self.total_height,
            }
        }
    }

    fn stitch_next_frame(&mut self, curr: Vec<u8>, row_bytes: usize) -> StitchStatus {
        let safe_top = self.safe_top;
        let safe_bottom = self.safe_bottom;
        let band_h = safe_bottom - safe_top;
        let match_w = self.match_width;

        if is_stationary_band(
            &self.last_frame,
            &curr,
            row_bytes,
            safe_top,
            safe_bottom,
            match_w,
        ) {
            return StitchStatus::NoChange;
        }

        let curr_features = extract_band_features(&curr, row_bytes, safe_top, safe_bottom, match_w);
        let Some(prev_features) = self.last_features.as_ref() else {
            return StitchStatus::LostOverlap;
        };

        let min_overlap = min_overlap_rows(band_h);
        let max_delta = band_h.saturating_sub(min_overlap);
        if max_delta == 0 {
            return StitchStatus::LostOverlap;
        }

        let candidates = find_downward_candidates(
            prev_features,
            &curr_features,
            band_h,
            min_overlap,
            max_delta,
        );
        let best_down = verify_downward_candidates(
            &self.last_frame,
            &curr,
            row_bytes,
            safe_top,
            safe_bottom,
            match_w,
            &candidates,
        );

        let Some(delta_y) = best_down else {
            if has_upward_match(
                &self.last_frame,
                &curr,
                prev_features,
                &curr_features,
                row_bytes,
                safe_top,
                safe_bottom,
                match_w,
                min_overlap,
                max_delta,
            ) {
                return StitchStatus::NoChange;
            }
            return StitchStatus::LostOverlap;
        };

        let remaining = self.max_height.saturating_sub(self.total_height);
        let effective_delta = delta_y.min(remaining);
        if effective_delta == 0 {
            return StitchStatus::MaxHeightReached {
                total_height: self.total_height,
            };
        }

        let footer_h = self.frame_height - safe_bottom;
        let keep_rows = self.total_height.saturating_sub(footer_h);
        self.buffer.truncate(keep_rows as usize * row_bytes);

        let new_content_start = (safe_bottom - delta_y) as usize;
        let new_content_end = new_content_start + effective_delta as usize;
        self.buffer
            .extend_from_slice(&curr[new_content_start * row_bytes..new_content_end * row_bytes]);
        if footer_h > 0 {
            let footer_start = safe_bottom as usize;
            let footer_end = self.frame_height as usize;
            self.buffer
                .extend_from_slice(&curr[footer_start * row_bytes..footer_end * row_bytes]);
        }

        self.total_height += effective_delta;
        self.frame_count += 1;
        self.last_frame = curr;
        self.last_features = Some(curr_features);

        if self.total_height >= self.max_height {
            StitchStatus::MaxHeightReached {
                total_height: self.total_height,
            }
        } else {
            StitchStatus::Appended {
                delta_y: effective_delta,
                total_height: self.total_height,
            }
        }
    }
}

fn compute_safe_band(height: u32) -> (u32, u32) {
    if height < 20 {
        return (0, height);
    }
    let margin = (height * STICKY_MARGIN_PCT) / 100;
    let safe_top = margin;
    let safe_bottom = height.saturating_sub(margin);
    if safe_bottom > safe_top + 4 {
        (safe_top, safe_bottom)
    } else {
        (0, height)
    }
}

fn compute_match_width(width: u32) -> u32 {
    if width >= 120 {
        width - 24
    } else {
        width
    }
}

fn min_overlap_rows(band_h: u32) -> u32 {
    if band_h < 16 {
        (band_h / 3).max(2)
    } else {
        (band_h / 8).clamp(8, 36)
    }
}

fn pack_frame(height: u32, stride: usize, row_bytes: usize, data: &[u8]) -> Vec<u8> {
    if stride == row_bytes {
        return data[..height as usize * row_bytes].to_vec();
    }
    let mut packed = Vec::with_capacity(height as usize * row_bytes);
    for row in 0..height as usize {
        let start = row * stride;
        packed.extend_from_slice(&data[start..start + row_bytes]);
    }
    packed
}
