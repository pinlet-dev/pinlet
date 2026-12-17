//! Pure-Rust screen recording parameters, validation, naming, and toolbar layout.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::geometry::{MonitorId, PhysSize, ScreenRect};

pub const MIN_RECORDING_SIDE: u32 = 16;
pub const MAX_RECORDING_SIDE: u32 = 7680;
pub const DEFAULT_BAR_GAP_PX: i32 = 10;

/// Supported native MP4 recording frame rates.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingFps {
    #[default]
    Fps30,
    Fps60,
}

impl RecordingFps {
    pub const fn as_u32(self) -> u32 {
        match self {
            Self::Fps30 => 30,
            Self::Fps60 => 60,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Fps30 => "30 fps",
            Self::Fps60 => "60 fps",
        }
    }
}

/// Active screen recording target mode.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RecordingMode {
    Region {
        monitor: MonitorId,
        rect: ScreenRect,
    },
    FullScreen {
        monitor: MonitorId,
        rect: ScreenRect,
    },
}

impl RecordingMode {
    pub const fn monitor(self) -> MonitorId {
        match self {
            Self::Region { monitor, .. } | Self::FullScreen { monitor, .. } => monitor,
        }
    }

    pub const fn rect(self) -> ScreenRect {
        match self {
            Self::Region { rect, .. } | Self::FullScreen { rect, .. } => rect,
        }
    }

    pub const fn is_fullscreen(self) -> bool {
        matches!(self, Self::FullScreen { .. })
    }
}

/// User actions emitted by the floating recording control bar.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RecordingControlAction {
    TogglePause,
    StopAndSave,
    CancelDiscard,
    ToggleCollapse,
}

/// Validated H.264/MP4 recording parameters ready for the Windows Media Foundation sink writer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingParams {
    pub mode: RecordingMode,
    /// Even-aligned capture rectangle clamped inside the monitor bounds.
    pub capture_rect: ScreenRect,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_bps: u32,
    pub output_path: PathBuf,
}

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum RecordingValidationError {
    #[error("recording region is empty or outside the monitor")]
    EmptyOrOutOfBounds,
    #[error("recording region is smaller than {MIN_RECORDING_SIDE}x{MIN_RECORDING_SIDE} px")]
    TooSmall,
    #[error("recording region exceeds {MAX_RECORDING_SIDE}x{MAX_RECORDING_SIDE} px")]
    TooLarge,
}

impl RecordingParams {
    /// Validates and normalizes recording geometry for H.264 encoding (even dimensions).
    pub fn validate(
        mode: RecordingMode,
        monitor_bounds: ScreenRect,
        fps: RecordingFps,
        output_path: PathBuf,
    ) -> Result<Self, RecordingValidationError> {
        let Some(clipped) = mode.rect().intersect(&monitor_bounds) else {
            return Err(RecordingValidationError::EmptyOrOutOfBounds);
        };
        let width = align_even_down(clipped.w);
        let height = align_even_down(clipped.h);
        if width < MIN_RECORDING_SIDE || height < MIN_RECORDING_SIDE {
            return Err(RecordingValidationError::TooSmall);
        }
        if width > MAX_RECORDING_SIDE || height > MAX_RECORDING_SIDE {
            return Err(RecordingValidationError::TooLarge);
        }
        let capture_rect = ScreenRect::new(clipped.x, clipped.y, width, height);
        let fps_u32 = fps.as_u32();
        let bitrate_bps = recommended_bitrate_bps(width, height, fps_u32);
        Ok(Self {
            mode,
            capture_rect,
            width,
            height,
            fps: fps_u32,
            bitrate_bps,
            output_path,
        })
    }

    pub fn local_crop(&self, monitor_bounds: ScreenRect) -> ScreenRect {
        self.capture_rect.to_local(monitor_bounds.origin())
    }
}

/// Rounds down to the nearest even integer as required by H.264 YUV 4:2:0 encoders.
pub const fn align_even_down(px: u32) -> u32 {
    px & !1
}

/// Computes a practical H.264 target bitrate scaled by pixel area and frame rate.
pub fn recommended_bitrate_bps(width: u32, height: u32, fps: u32) -> u32 {
    let pixels = u64::from(width) * u64::from(height);
    let base_1080p = 1920_u64 * 1080_u64;
    let fps_scale = if fps >= 60 { 150 } else { 100 };
    // ~8 Mbps at 1080p30, ~12 Mbps at 1080p60, clamped to [2 Mbps, 24 Mbps].
    let scaled =
        (8_000_000_u64.saturating_mul(pixels) / base_1080p).saturating_mul(fps_scale) / 100;
    scaled.clamp(2_000_000, 24_000_000) as u32
}

/// Formats elapsed recording duration as `MM:SS` (or `H:MM:SS` past one hour).
pub fn format_recording_timer(elapsed_ms: u64) -> String {
    let total_secs = elapsed_ms / 1000;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Builds a timestamped `.mp4` output path inside `dir`.
pub fn next_recording_path(dir: &Path, unix_secs: u64) -> PathBuf {
    let candidate = dir.join(format!("Pinlet_Rec_{unix_secs}.mp4"));
    if !candidate.exists() {
        return candidate;
    }
    for suffix in 1_u32..=999 {
        let next = dir.join(format!("Pinlet_Rec_{unix_secs}_{suffix}.mp4"));
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("Pinlet_Rec_{unix_secs}_final.mp4"))
}

/// Places the floating recording control bar outside the capture region with automatic
/// monitor-edge avoidance, or centered at the top edge for full-screen recordings.
pub fn place_recording_bar(
    mode: RecordingMode,
    monitor_bounds: ScreenRect,
    bar_size: PhysSize,
    gap_px: i32,
) -> ScreenRect {
    let gap = i64::from(gap_px.max(0));
    let mon_x = i64::from(monitor_bounds.x);
    let mon_y = i64::from(monitor_bounds.y);
    let bar_w = i64::from(bar_size.w);
    let bar_h = i64::from(bar_size.h);
    let max_x = monitor_bounds.right().saturating_sub(bar_w).max(mon_x);
    let max_y = monitor_bounds.bottom().saturating_sub(bar_h).max(mon_y);

    if mode.is_fullscreen() {
        let x = mon_x
            .saturating_add(i64::from(monitor_bounds.w.saturating_sub(bar_size.w) / 2))
            .clamp(mon_x, max_x);
        let y = mon_y.saturating_add(gap).clamp(mon_y, max_y);
        return ScreenRect::new(x as i32, y as i32, bar_size.w, bar_size.h);
    }

    let region = mode.rect();
    let centered_x = i64::from(region.x)
        .saturating_add((i64::from(region.w) - bar_w) / 2)
        .clamp(mon_x, max_x);

    // 1. Prefer below the capture region.
    let below_y = region.bottom().saturating_add(gap);
    if below_y.saturating_add(bar_h) <= monitor_bounds.bottom() {
        return ScreenRect::new(centered_x as i32, below_y as i32, bar_size.w, bar_size.h);
    }

    // 2. Fall back above the capture region.
    let above_y = i64::from(region.y)
        .saturating_sub(gap)
        .saturating_sub(bar_h);
    if above_y >= mon_y {
        return ScreenRect::new(centered_x as i32, above_y as i32, bar_size.w, bar_size.h);
    }

    // 3. Fall back to the right or left outer edge when vertically tight.
    let centered_y = i64::from(region.y)
        .saturating_add((i64::from(region.h) - bar_h) / 2)
        .clamp(mon_y, max_y);
    let right_x = region.right().saturating_add(gap);
    if right_x.saturating_add(bar_w) <= monitor_bounds.right() {
        return ScreenRect::new(right_x as i32, centered_y as i32, bar_size.w, bar_size.h);
    }
    let left_x = i64::from(region.x)
        .saturating_sub(gap)
        .saturating_sub(bar_w);
    if left_x >= mon_x {
        return ScreenRect::new(left_x as i32, centered_y as i32, bar_size.w, bar_size.h);
    }

    // 4. Last resort (region covers entire screen): top-center inside monitor.
    ScreenRect::new(
        centered_x as i32,
        mon_y.saturating_add(gap).clamp(mon_y, max_y) as i32,
        bar_size.w,
        bar_size.h,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: ScreenRect = ScreenRect::new(0, 0, 1920, 1080);

    #[test]
    fn validates_and_even_aligns_mp4_recording_params() {
        let mode = RecordingMode::Region {
            monitor: MonitorId(1),
            rect: ScreenRect::new(100, 100, 641, 483),
        };
        let params =
            RecordingParams::validate(mode, MONITOR, RecordingFps::Fps60, PathBuf::from("out.mp4"))
                .unwrap();
        assert_eq!(params.width, 640);
        assert_eq!(params.height, 482);
        assert_eq!(params.fps, 60);
        assert!(params.bitrate_bps >= 2_000_000);
        assert_eq!(
            params.local_crop(MONITOR),
            ScreenRect::new(100, 100, 640, 482)
        );
    }

    #[test]
    fn rejects_tiny_or_disjoint_recording_regions() {
        let tiny = RecordingMode::Region {
            monitor: MonitorId(1),
            rect: ScreenRect::new(10, 10, 10, 10),
        };
        assert_eq!(
            RecordingParams::validate(tiny, MONITOR, RecordingFps::Fps30, PathBuf::from("a.mp4")),
            Err(RecordingValidationError::TooSmall)
        );
        let outside = RecordingMode::Region {
            monitor: MonitorId(1),
            rect: ScreenRect::new(3000, 0, 400, 300),
        };
        assert_eq!(
            RecordingParams::validate(
                outside,
                MONITOR,
                RecordingFps::Fps30,
                PathBuf::from("a.mp4")
            ),
            Err(RecordingValidationError::EmptyOrOutOfBounds)
        );
    }

    #[test]
    fn formats_recording_timer_mm_ss_and_hours() {
        assert_eq!(format_recording_timer(0), "00:00");
        assert_eq!(format_recording_timer(65_999), "01:05");
        assert_eq!(format_recording_timer(3_661_000), "1:01:01");
    }

    #[test]
    fn places_control_bar_avoiding_screen_edges() {
        let bar = PhysSize::new(260, 40);
        // Normal middle region -> placed below.
        let mid = RecordingMode::Region {
            monitor: MonitorId(1),
            rect: ScreenRect::new(400, 300, 500, 300),
        };
        let below = place_recording_bar(mid, MONITOR, bar, 10);
        assert_eq!(below.y, 610);

        // Near bottom edge -> flips above.
        let bottom = RecordingMode::Region {
            monitor: MonitorId(1),
            rect: ScreenRect::new(400, 760, 500, 310),
        };
        let above = place_recording_bar(bottom, MONITOR, bar, 10);
        assert_eq!(above.y, 710);

        // Full-screen -> centered at top.
        let full = RecordingMode::FullScreen {
            monitor: MonitorId(1),
            rect: MONITOR,
        };
        let top = place_recording_bar(full, MONITOR, bar, 12);
        assert_eq!(top, ScreenRect::new((1920 - 260) / 2, 12, 260, 40));
    }
}
