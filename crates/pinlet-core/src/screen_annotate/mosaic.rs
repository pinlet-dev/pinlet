//! Pure-Rust pixel-block mean mosaic engine in original virtual-desktop coordinates.

use crate::{geometry::ScreenRect, image::CpuImage};

use super::{CanvasRect, MosaicAnnotation};

/// Single solid-colored mosaic block in original desktop image coordinates.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MosaicTile {
    pub rect: CanvasRect,
    pub bgra: [u8; 4],
}

/// Checks whether a mosaic region intersects a monitor's bounds in desktop-image space.
pub fn mosaic_intersects_monitor(
    desktop: ScreenRect,
    monitor_bounds: ScreenRect,
    mosaic: &MosaicAnnotation,
) -> bool {
    let Some((x0, y0, x1, y1)) = clamped_image_bounds(desktop, mosaic.rect) else {
        return false;
    };
    let mx0 = monitor_bounds.x - desktop.x;
    let my0 = monitor_bounds.y - desktop.y;
    let mx1 = mx0 + monitor_bounds.w as i32;
    let my1 = my0 + monitor_bounds.h as i32;
    x0 < mx1 && x1 > mx0 && y0 < my1 && y1 > my0
}

/// Computes block-averaged mosaic tiles for `mosaic` from the frozen per-monitor images.
///
/// The block grid aligns to the global desktop origin `(0, 0)` so expanding a mosaic
/// during live drag keeps existing blocks stationary, while each block averages only
/// the pixels inside the clamped mosaic rectangle.
pub fn compute_mosaic_tiles(
    desktop: ScreenRect,
    monitors: &[(ScreenRect, &CpuImage)],
    mosaic: &MosaicAnnotation,
) -> Vec<MosaicTile> {
    let Some((x0, y0, x1, y1)) = clamped_image_bounds(desktop, mosaic.rect) else {
        return Vec::new();
    };
    let sources = monitor_sources(desktop, monitors);
    if sources.is_empty() {
        return Vec::new();
    }

    let bs = mosaic.block_size.max(1) as i32;
    let start_bx = x0.div_euclid(bs) * bs;
    let start_by = y0.div_euclid(bs) * bs;
    let cols = ((x1 - start_bx + bs - 1) / bs).max(0) as usize;
    let rows = ((y1 - start_by + bs - 1) / bs).max(0) as usize;
    let mut tiles = Vec::with_capacity(cols.saturating_mul(rows));

    let mut by = start_by;
    while by < y1 {
        let cy0 = by.max(y0);
        let cy1 = (by + bs).min(y1);
        let mut bx = start_bx;
        while bx < x1 {
            let cx0 = bx.max(x0);
            let cx1 = (bx + bs).min(x1);
            let bgra = average_cell_bgra(&sources, cx0, cy0, cx1, cy1);
            tiles.push(MosaicTile {
                rect: CanvasRect::new(
                    cx0 as f32,
                    cy0 as f32,
                    (cx1 - cx0) as f32,
                    (cy1 - cy0) as f32,
                ),
                bgra,
            });
            bx += bs;
        }
        by += bs;
    }
    tiles
}

/// Applies a sequence of `mosaics` to a cloned set of monitor images in chronological order.
pub fn apply_mosaics_to_monitors(
    desktop: ScreenRect,
    monitors: &[(ScreenRect, &CpuImage)],
    mosaics: &[MosaicAnnotation],
) -> Vec<(ScreenRect, CpuImage)> {
    let mut working: Vec<(ScreenRect, CpuImage)> = monitors
        .iter()
        .map(|&(bounds, img)| (bounds, img.clone()))
        .collect();
    for mosaic in mosaics {
        let refs: Vec<(ScreenRect, &CpuImage)> =
            working.iter().map(|(bounds, img)| (*bounds, img)).collect();
        let tiles = compute_mosaic_tiles(desktop, &refs, mosaic);
        for (bounds, img) in &mut working {
            paint_tiles_into_monitor(desktop, *bounds, img, &tiles);
        }
    }
    working
}

/// Computes a single monitor's mosaicked image while still sampling cross-monitor seams
/// cleanly from all frozen monitor captures.
pub fn apply_mosaics_to_single_monitor(
    desktop: ScreenRect,
    all_monitors: &[(ScreenRect, &CpuImage)],
    target_index: usize,
    mosaics: &[MosaicAnnotation],
) -> CpuImage {
    let Some(&(target_bounds, target_img)) = all_monitors.get(target_index) else {
        return CpuImage::new_zeroed(Default::default());
    };
    if mosaics.is_empty() {
        return target_img.clone();
    }
    // Check whether any mosaic overlaps both this monitor and another monitor.
    let mut out = target_img.clone();
    let cross_monitor = all_monitors.len() > 1
        && mosaics.iter().any(|m| {
            mosaic_intersects_monitor(desktop, target_bounds, m)
                && all_monitors.iter().enumerate().any(|(i, &(b, _))| {
                    i != target_index && mosaic_intersects_monitor(desktop, b, m)
                })
        });

    if cross_monitor {
        let mut all = apply_mosaics_to_monitors(desktop, all_monitors, mosaics);
        return all.swap_remove(target_index).1;
    }

    for mosaic in mosaics {
        if !mosaic_intersects_monitor(desktop, target_bounds, mosaic) {
            continue;
        }
        let tiles = compute_mosaic_tiles(desktop, &[(target_bounds, &out)], mosaic);
        paint_tiles_into_monitor(desktop, target_bounds, &mut out, &tiles);
    }
    out
}

fn paint_tiles_into_monitor(
    desktop: ScreenRect,
    monitor_bounds: ScreenRect,
    image: &mut CpuImage,
    tiles: &[MosaicTile],
) {
    if image.size.is_empty() || tiles.is_empty() {
        return;
    }
    let ox = monitor_bounds.x - desktop.x;
    let oy = monitor_bounds.y - desktop.y;
    let mw = image.size.w as i32;
    let mh = image.size.h as i32;
    let stride = image.stride;

    for tile in tiles {
        let lx0 = (tile.rect.x as i32 - ox).max(0);
        let ly0 = (tile.rect.y as i32 - oy).max(0);
        let lx1 = (tile.rect.right() as i32 - ox).min(mw);
        let ly1 = (tile.rect.bottom() as i32 - oy).min(mh);
        if lx0 >= lx1 || ly0 >= ly1 {
            continue;
        }
        for y in ly0..ly1 {
            let row = y as usize * stride;
            for x in lx0..lx1 {
                let off = row + x as usize * 4;
                if off + 4 <= image.data.len() {
                    image.data[off..off + 4].copy_from_slice(&tile.bgra);
                }
            }
        }
    }
}

struct MonitorSource<'a> {
    ox: i32,
    oy: i32,
    right: i32,
    bottom: i32,
    image: &'a CpuImage,
}

fn monitor_sources<'a>(
    desktop: ScreenRect,
    monitors: &[(ScreenRect, &'a CpuImage)],
) -> Vec<MonitorSource<'a>> {
    monitors
        .iter()
        .filter(|(_, img)| !img.size.is_empty())
        .map(|&(bounds, image)| {
            let ox = bounds.x - desktop.x;
            let oy = bounds.y - desktop.y;
            MonitorSource {
                ox,
                oy,
                right: ox + image.size.w as i32,
                bottom: oy + image.size.h as i32,
                image,
            }
        })
        .collect()
}

fn average_cell_bgra(sources: &[MonitorSource<'_>], x0: i32, y0: i32, x1: i32, y1: i32) -> [u8; 4] {
    // Fast path: the entire cell falls inside a single monitor.
    if let Some(src) = sources
        .iter()
        .find(|s| x0 >= s.ox && x1 <= s.right && y0 >= s.oy && y1 <= s.bottom)
    {
        return average_single_monitor(src, x0, y0, x1, y1);
    }

    let mut sum_b = 0u64;
    let mut sum_g = 0u64;
    let mut sum_r = 0u64;
    let mut count = 0u64;
    for y in y0..y1 {
        for x in x0..x1 {
            if let Some(src) = sources
                .iter()
                .find(|s| x >= s.ox && x < s.right && y >= s.oy && y < s.bottom)
            {
                let lx = (x - src.ox) as usize;
                let ly = (y - src.oy) as usize;
                let off = ly * src.image.stride + lx * 4;
                if off + 3 < src.image.data.len() {
                    sum_b += u64::from(src.image.data[off]);
                    sum_g += u64::from(src.image.data[off + 1]);
                    sum_r += u64::from(src.image.data[off + 2]);
                    count += 1;
                }
            }
        }
    }
    finalize_average(sum_b, sum_g, sum_r, count)
}

fn average_single_monitor(src: &MonitorSource<'_>, x0: i32, y0: i32, x1: i32, y1: i32) -> [u8; 4] {
    let lx0 = (x0 - src.ox) as usize;
    let lx1 = (x1 - src.ox) as usize;
    let ly0 = (y0 - src.oy) as usize;
    let ly1 = (y1 - src.oy) as usize;
    let stride = src.image.stride;
    let data = &src.image.data;

    let mut sum_b = 0u64;
    let mut sum_g = 0u64;
    let mut sum_r = 0u64;
    let mut count = 0u64;

    for ly in ly0..ly1 {
        let row_start = ly * stride + lx0 * 4;
        let row_end = ly * stride + lx1 * 4;
        let Some(row) = data.get(row_start..row_end) else {
            continue;
        };
        for px in row.as_chunks::<4>().0 {
            sum_b += u64::from(px[0]);
            sum_g += u64::from(px[1]);
            sum_r += u64::from(px[2]);
            count += 1;
        }
    }
    finalize_average(sum_b, sum_g, sum_r, count)
}

fn finalize_average(sum_b: u64, sum_g: u64, sum_r: u64, count: u64) -> [u8; 4] {
    if count == 0 {
        return [0, 0, 0, 255];
    }
    let half = count / 2;
    [
        ((sum_b + half) / count) as u8,
        ((sum_g + half) / count) as u8,
        ((sum_r + half) / count) as u8,
        255,
    ]
}

fn clamped_image_bounds(desktop: ScreenRect, rect: CanvasRect) -> Option<(i32, i32, i32, i32)> {
    if desktop.is_empty() || rect.is_empty() {
        return None;
    }
    let max_w = desktop.w as f32;
    let max_h = desktop.h as f32;
    let x0 = rect.x.floor().clamp(0.0, max_w) as i32;
    let y0 = rect.y.floor().clamp(0.0, max_h) as i32;
    let x1 = rect.right().ceil().clamp(0.0, max_w) as i32;
    let y1 = rect.bottom().ceil().clamp(0.0, max_h) as i32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some((x0, y0, x1, y1))
}
