//! Pure-Rust WYSIWYG viewport compositing and anti-aliased annotation rasterization.

use crate::{
    geometry::{PhysSize, ScreenRect},
    image::CpuImage,
};

use super::{
    apply_mosaics_to_monitors, compute_mosaic_tiles, AnnotationItem, ArrowAnnotation, CanvasPoint,
    EraserStroke, MosaicAnnotation, RectAnnotation, ScreenAnnotateState,
};

/// Renders the exact WYSIWYG view seen inside `target_window` (in virtual-desktop
/// physical coordinates) from the frozen per-monitor snapshots and all annotations.
///
/// Layering order matches live Direct2D rendering:
/// 1. Original frozen desktop screenshot with all `Mosaic` regions pixel-block averaged.
/// 2. All vector annotations (`Brush`, `Rect`, `Arrow`) rasterized sharply on top.
///
/// Output image size equals `target_window.size()` in straight-alpha opaque BGRA8.
pub fn render_viewport_image(
    state: &ScreenAnnotateState,
    monitors: &[(ScreenRect, &CpuImage)],
    target_window: ScreenRect,
) -> CpuImage {
    let out_size = target_window.size();
    if out_size.is_empty() {
        return CpuImage::new_zeroed(PhysSize::default());
    }
    let vp = state.viewport();
    let desktop = vp.desktop_bounds();
    let win_ox = (target_window.x - desktop.x) as f32;
    let win_oy = (target_window.y - desktop.y) as f32;

    // Layer 1: apply epoch-0 local mosaic regions (before the first eraser) onto frozen captures.
    let all_items: Vec<&AnnotationItem> = state.all_items().collect();
    let first_eraser = all_items
        .iter()
        .position(|item| matches!(item, AnnotationItem::EraserStroke(_)));
    let epoch0_end = first_eraser.unwrap_or(all_items.len());
    let mosaics: Vec<MosaicAnnotation> = all_items[..epoch0_end]
        .iter()
        .filter_map(|item| match item {
            AnnotationItem::Mosaic(mosaic) => Some(*mosaic),
            _ => None,
        })
        .collect();

    let original_view = first_eraser.map(|_| sample_viewport(monitors, vp, target_window));
    let mut output = if mosaics.is_empty() {
        original_view
            .clone()
            .unwrap_or_else(|| sample_viewport(monitors, vp, target_window))
    } else {
        let mosaicked = apply_mosaics_to_monitors(desktop, monitors, &mosaics);
        let refs: Vec<(ScreenRect, &CpuImage)> = mosaicked
            .iter()
            .map(|(bounds, img)| (*bounds, img))
            .collect();
        sample_viewport(&refs, vp, target_window)
    };

    // Layer 2: render epoch 0 vector annotations, then process eraser boundaries & later epochs.
    rasterize_vector_items(&mut output, state, &all_items[..epoch0_end], win_ox, win_oy);
    if let (Some(start), Some(original)) = (first_eraser, &original_view) {
        let mut cursor = start;
        while cursor < all_items.len() {
            if let AnnotationItem::EraserStroke(stroke) = all_items[cursor] {
                rasterize_eraser(&mut output, original, state, stroke, win_ox, win_oy);
                cursor += 1;
                continue;
            }
            let next_eraser = all_items[cursor..]
                .iter()
                .position(|item| matches!(item, AnnotationItem::EraserStroke(_)))
                .map_or(all_items.len(), |off| cursor + off);
            let epoch = &all_items[cursor..next_eraser];
            for item in epoch {
                if let AnnotationItem::Mosaic(mosaic) = item {
                    rasterize_mosaic(&mut output, monitors, state, mosaic, win_ox, win_oy);
                }
            }
            rasterize_vector_items(&mut output, state, epoch, win_ox, win_oy);
            cursor = next_eraser;
        }
    }
    force_opaque_alpha(&mut output);
    output
}

fn sample_viewport(
    monitors: &[(ScreenRect, &CpuImage)],
    vp: &super::Viewport,
    target_window: ScreenRect,
) -> CpuImage {
    let out_size = target_window.size();
    let desktop = vp.desktop_bounds();
    let zoom = vp.zoom();
    let (pan_x, pan_y) = vp.pan();
    if (zoom - 1.0).abs() < 1e-6 && pan_x.abs() < 1e-6 && pan_y.abs() < 1e-6 {
        if let Some((_, image)) = monitors
            .iter()
            .find(|(bounds, img)| *bounds == target_window && img.size == out_size)
        {
            return (*image).clone();
        }
    }
    let win_ox = (target_window.x - desktop.x) as f32;
    let win_oy = (target_window.y - desktop.y) as f32;
    sample_monitors(
        monitors, desktop, out_size, win_ox, win_oy, zoom, pan_x, pan_y,
    )
}

fn rasterize_vector_items(
    output: &mut CpuImage,
    state: &ScreenAnnotateState,
    items: &[&AnnotationItem],
    win_ox: f32,
    win_oy: f32,
) {
    let stroke_radius = |px: f32| (px * state.viewport().zoom()) * 0.5;
    for item in items {
        match item {
            AnnotationItem::Brush(stroke) => {
                let bgra = stroke.color.bgra8();
                rasterize_polyline(
                    output,
                    state,
                    &stroke.points,
                    stroke_radius(stroke.width.px()),
                    win_ox,
                    win_oy,
                    |_, _| bgra,
                );
            }
            AnnotationItem::Rect(rect) => rasterize_rect(output, state, rect, win_ox, win_oy),
            AnnotationItem::Arrow(arrow) => rasterize_arrow(output, state, arrow, win_ox, win_oy),
            AnnotationItem::Mosaic(_)
            | AnnotationItem::TextNote(_)
            | AnnotationItem::EraserStroke(_) => {}
        }
    }
}

fn rasterize_mosaic(
    image: &mut CpuImage,
    monitors: &[(ScreenRect, &CpuImage)],
    state: &ScreenAnnotateState,
    mosaic: &MosaicAnnotation,
    win_ox: f32,
    win_oy: f32,
) {
    if mosaic.rect.is_empty() || image.size.is_empty() {
        return;
    }
    let tiles = compute_mosaic_tiles(state.viewport().desktop_bounds(), monitors, mosaic);
    let w = image.size.w as i32;
    let h = image.size.h as i32;
    let stride = image.stride;
    for tile in tiles {
        let tl = image_to_out(
            state,
            CanvasPoint::new(tile.rect.x, tile.rect.y),
            win_ox,
            win_oy,
        );
        let br = image_to_out(
            state,
            CanvasPoint::new(tile.rect.right(), tile.rect.bottom()),
            win_ox,
            win_oy,
        );
        let x0 = tl.x.floor().clamp(0.0, w as f32) as i32;
        let y0 = tl.y.floor().clamp(0.0, h as f32) as i32;
        let x1 = br.x.ceil().clamp(0.0, w as f32) as i32;
        let y1 = br.y.ceil().clamp(0.0, h as f32) as i32;
        for y in y0..y1 {
            let row = y as usize * stride;
            for x in x0..x1 {
                let off = row + x as usize * 4;
                if off + 4 <= image.data.len() {
                    image.data[off..off + 4].copy_from_slice(&tile.bgra);
                }
            }
        }
    }
}

fn rasterize_eraser(
    image: &mut CpuImage,
    original: &CpuImage,
    state: &ScreenAnnotateState,
    stroke: &EraserStroke,
    win_ox: f32,
    win_oy: f32,
) {
    if original.size != image.size {
        return;
    }
    let radius = (stroke.width.eraser_diameter_px() * state.viewport().zoom()) * 0.5;
    rasterize_polyline(
        image,
        state,
        &stroke.points,
        radius,
        win_ox,
        win_oy,
        |x, y| read_pixel(original, x, y),
    );
}

fn rasterize_polyline(
    image: &mut CpuImage,
    state: &ScreenAnnotateState,
    points: &[CanvasPoint],
    radius: f32,
    win_ox: f32,
    win_oy: f32,
    mut color_at: impl FnMut(usize, usize) -> [u8; 4],
) {
    if points.is_empty() || image.size.is_empty() {
        return;
    }
    if points.len() == 1 {
        let p = image_to_out(state, points[0], win_ox, win_oy);
        paint_capsule(image, p, p, radius, &mut color_at);
        return;
    }
    for pair in points.windows(2) {
        let a = image_to_out(state, pair[0], win_ox, win_oy);
        let b = image_to_out(state, pair[1], win_ox, win_oy);
        paint_capsule(image, a, b, radius, &mut color_at);
    }
}

/// Forces every BGRA pixel's alpha channel to `0xFF` (fully opaque) so exported
/// bitmaps never turn transparent or white in downstream clipboard/image readers.
fn force_opaque_alpha(image: &mut CpuImage) {
    if image.size.is_empty() {
        return;
    }
    let row_bytes = (image.size.w as usize).saturating_mul(4);
    for row in 0..image.size.h as usize {
        let start = row.saturating_mul(image.stride);
        let Some(slice) = image.data.get_mut(start..start.saturating_add(row_bytes)) else {
            break;
        };
        for pixel in slice.as_chunks_mut::<4>().0 {
            pixel[3] = 0xff;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sample_monitors(
    monitors: &[(ScreenRect, &CpuImage)],
    desktop: ScreenRect,
    out_size: PhysSize,
    win_ox: f32,
    win_oy: f32,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
) -> CpuImage {
    let mut out = CpuImage::new_zeroed(out_size);
    if out.data.is_empty() || monitors.is_empty() {
        return out;
    }

    let sources: Vec<(f32, f32, f32, f32, &CpuImage)> = monitors
        .iter()
        .filter(|(_, img)| !img.size.is_empty())
        .map(|(bounds, img)| {
            let ox = (bounds.x - desktop.x) as f32;
            let oy = (bounds.y - desktop.y) as f32;
            (ox, oy, ox + bounds.w as f32, oy + bounds.h as f32, *img)
        })
        .collect();
    if sources.is_empty() {
        return out;
    }

    let inv_zoom = 1.0 / zoom;
    let out_w = out_size.w as usize;
    let out_h = out_size.h as usize;

    for py in 0..out_h {
        let sy = win_oy + py as f32 + 0.5;
        let iy = (sy - pan_y) * inv_zoom - 0.5;
        let row_offset = py * out.stride;
        for px in 0..out_w {
            let sx = win_ox + px as f32 + 0.5;
            let ix = (sx - pan_x) * inv_zoom - 0.5;
            let pixel = sample_desktop(&sources, ix, iy);
            let off = row_offset + px * 4;
            out.data[off..off + 4].copy_from_slice(&pixel);
        }
    }
    out
}

fn sample_desktop(sources: &[(f32, f32, f32, f32, &CpuImage)], ix: f32, iy: f32) -> [u8; 4] {
    let cx = ix + 0.5;
    let cy = iy + 0.5;
    for &(ox, oy, right, bottom, image) in sources {
        if cx >= ox && cx < right && cy >= oy && cy < bottom {
            return bilinear_sample(image, ix - ox, iy - oy);
        }
    }
    [0, 0, 0, 255]
}

fn bilinear_sample(image: &CpuImage, lx: f32, ly: f32) -> [u8; 4] {
    let max_x = image.size.w.saturating_sub(1) as i32;
    let max_y = image.size.h.saturating_sub(1) as i32;
    let x_clamped = lx.clamp(0.0, max_x as f32);
    let y_clamped = ly.clamp(0.0, max_y as f32);
    let x0 = x_clamped.floor() as i32;
    let y0 = y_clamped.floor() as i32;
    let x1 = (x0 + 1).min(max_x);
    let y1 = (y0 + 1).min(max_y);
    let fx = x_clamped - x0 as f32;
    let fy = y_clamped - y0 as f32;

    let p00 = read_pixel(image, x0 as usize, y0 as usize);
    let p10 = read_pixel(image, x1 as usize, y0 as usize);
    let p01 = read_pixel(image, x0 as usize, y1 as usize);
    let p11 = read_pixel(image, x1 as usize, y1 as usize);

    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;

    let b = (p00[0] as f32 * w00 + p10[0] as f32 * w10 + p01[0] as f32 * w01 + p11[0] as f32 * w11)
        .round()
        .clamp(0.0, 255.0) as u8;
    let g = (p00[1] as f32 * w00 + p10[1] as f32 * w10 + p01[1] as f32 * w01 + p11[1] as f32 * w11)
        .round()
        .clamp(0.0, 255.0) as u8;
    let r = (p00[2] as f32 * w00 + p10[2] as f32 * w10 + p01[2] as f32 * w01 + p11[2] as f32 * w11)
        .round()
        .clamp(0.0, 255.0) as u8;
    [b, g, r, 255]
}

fn read_pixel(image: &CpuImage, x: usize, y: usize) -> [u8; 4] {
    let off = y * image.stride + x * 4;
    if off + 4 <= image.data.len() {
        [
            image.data[off],
            image.data[off + 1],
            image.data[off + 2],
            255,
        ]
    } else {
        [0, 0, 0, 255]
    }
}

fn image_to_out(
    state: &ScreenAnnotateState,
    img: CanvasPoint,
    win_ox: f32,
    win_oy: f32,
) -> CanvasPoint {
    let s = state.viewport().image_to_screen(img);
    CanvasPoint::new(s.x - win_ox, s.y - win_oy)
}

fn rasterize_rect(
    image: &mut CpuImage,
    state: &ScreenAnnotateState,
    rect_item: &RectAnnotation,
    win_ox: f32,
    win_oy: f32,
) {
    if rect_item.rect.is_empty() || image.size.is_empty() {
        return;
    }
    let tl = image_to_out(
        state,
        CanvasPoint::new(rect_item.rect.x, rect_item.rect.y),
        win_ox,
        win_oy,
    );
    let br = image_to_out(
        state,
        CanvasPoint::new(rect_item.rect.right(), rect_item.rect.bottom()),
        win_ox,
        win_oy,
    );
    let half_stroke = (rect_item.width.px() * state.viewport().zoom()) * 0.5;
    let bgra = rect_item.color.bgra8();

    let w = image.size.w as i32;
    let h = image.size.h as i32;
    let cx = (tl.x + br.x) * 0.5;
    let cy = (tl.y + br.y) * 0.5;
    let hx = (br.x - tl.x).abs() * 0.5;
    let hy = (br.y - tl.y).abs() * 0.5;
    let outer_hx = hx + half_stroke;
    let outer_hy = hy + half_stroke;
    let inner_hx = hx - half_stroke;
    let inner_hy = hy - half_stroke;
    let has_hollow = inner_hx > 0.0 && inner_hy > 0.0;

    let min_x = (cx - outer_hx - 1.0).floor().max(0.0) as i32;
    let max_x = (cx + outer_hx + 1.0).ceil().min((w - 1) as f32) as i32;
    let min_y = (cy - outer_hy - 1.0).floor().max(0.0) as i32;
    let max_y = (cy + outer_hy + 1.0).ceil().min((h - 1) as f32) as i32;
    if min_x > max_x || min_y > max_y {
        return;
    }

    let skip_x0 = (cx - inner_hx + 1.0).ceil() as i32;
    let skip_x1 = (cx + inner_hx - 1.0).floor() as i32;
    let skip_y0 = (cy - inner_hy + 1.0).ceil() as i32;
    let skip_y1 = (cy + inner_hy - 1.0).floor() as i32;
    let stride = image.stride;

    for y in min_y..=max_y {
        let py = y as f32 + 0.5;
        let dy_abs = (py - cy).abs();
        let row = y as usize * stride;
        let in_hollow_row = has_hollow && y >= skip_y0 && y <= skip_y1 && skip_x0 <= skip_x1;
        let mut x = min_x;
        while x <= max_x {
            if in_hollow_row && x == skip_x0 {
                x = skip_x1 + 1;
                continue;
            }
            let px = x as f32 + 0.5;
            let dx_abs = (px - cx).abs();
            let d_out = (dx_abs - outer_hx).max(dy_abs - outer_hy);
            let d = if has_hollow {
                let d_in = (dx_abs - inner_hx).max(dy_abs - inner_hy);
                d_out.max(-d_in)
            } else {
                d_out
            };
            let alpha = (0.5 - d).clamp(0.0, 1.0);
            if alpha > 0.0 {
                blend_pixel(&mut image.data[row + x as usize * 4..], bgra, alpha);
            }
            x += 1;
        }
    }
}

fn rasterize_arrow(
    image: &mut CpuImage,
    state: &ScreenAnnotateState,
    arrow: &ArrowAnnotation,
    win_ox: f32,
    win_oy: f32,
) {
    if image.size.is_empty() {
        return;
    }
    let Some(geom) = arrow.geometry() else {
        return;
    };
    let bgra = arrow.color.bgra8();
    let zoom = state.viewport().zoom();
    let shaft_a = image_to_out(state, geom.shaft_start, win_ox, win_oy);
    let shaft_b = image_to_out(state, geom.shaft_end, win_ox, win_oy);
    let radius = (geom.shaft_width * zoom) * 0.5;
    draw_capsule(image, shaft_a, shaft_b, radius, bgra);

    let head = [
        image_to_out(state, geom.head[0], win_ox, win_oy),
        image_to_out(state, geom.head[1], win_ox, win_oy),
        image_to_out(state, geom.head[2], win_ox, win_oy),
    ];
    fill_triangle(image, head[0], head[1], head[2], bgra);
}

fn fill_triangle(
    image: &mut CpuImage,
    a: CanvasPoint,
    b: CanvasPoint,
    c: CanvasPoint,
    bgra: [u8; 4],
) {
    let area2 = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if !area2.is_finite() || area2.abs() < 1e-4 {
        return;
    }
    let sign = area2.signum();
    let w = image.size.w as i32;
    let h = image.size.h as i32;
    let min_x = (a.x.min(b.x).min(c.x) - 1.5).floor().max(0.0) as i32;
    let max_x = (a.x.max(b.x).max(c.x) + 1.5).ceil().min((w - 1) as f32) as i32;
    let min_y = (a.y.min(b.y).min(c.y) - 1.5).floor().max(0.0) as i32;
    let max_y = (a.y.max(b.y).max(c.y) + 1.5).ceil().min((h - 1) as f32) as i32;
    if min_x > max_x || min_y > max_y {
        return;
    }

    let stride = image.stride;
    for y in min_y..=max_y {
        let py = y as f32 + 0.5;
        let row = y as usize * stride;
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let p = CanvasPoint::new(px, py);
            let c0 = (b.x - a.x) * (py - a.y) - (b.y - a.y) * (px - a.x);
            let c1 = (c.x - b.x) * (py - b.y) - (c.y - b.y) * (px - b.x);
            let c2 = (a.x - c.x) * (py - c.y) - (a.y - c.y) * (px - c.x);
            let inside = c0 * sign >= 0.0 && c1 * sign >= 0.0 && c2 * sign >= 0.0;
            let dist = point_to_segment_dist(p, a, b)
                .min(point_to_segment_dist(p, b, c))
                .min(point_to_segment_dist(p, c, a));
            let sdf = if inside { -dist } else { dist };
            let alpha = (0.5 - sdf).clamp(0.0, 1.0);
            if alpha > 0.0 {
                blend_pixel(&mut image.data[row + x as usize * 4..], bgra, alpha);
            }
        }
    }
}

fn draw_capsule(image: &mut CpuImage, a: CanvasPoint, b: CanvasPoint, radius: f32, bgra: [u8; 4]) {
    paint_capsule(image, a, b, radius, |_, _| bgra);
}

fn paint_capsule(
    image: &mut CpuImage,
    a: CanvasPoint,
    b: CanvasPoint,
    radius: f32,
    mut color_at: impl FnMut(usize, usize) -> [u8; 4],
) {
    let w = image.size.w as i32;
    let h = image.size.h as i32;
    let pad = radius + 1.0;
    let min_x = (a.x.min(b.x) - pad).floor().max(0.0) as i32;
    let max_x = (a.x.max(b.x) + pad).ceil().min((w - 1) as f32) as i32;
    let min_y = (a.y.min(b.y) - pad).floor().max(0.0) as i32;
    let max_y = (a.y.max(b.y) + pad).ceil().min((h - 1) as f32) as i32;
    if min_x > max_x || min_y > max_y {
        return;
    }

    let stride = image.stride;
    for y in min_y..=max_y {
        let py = y as f32 + 0.5;
        let row = y as usize * stride;
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let dist = point_to_segment_dist(CanvasPoint::new(px, py), a, b);
            let alpha = (radius + 0.5 - dist).clamp(0.0, 1.0);
            if alpha > 0.0 {
                let bgra = color_at(x as usize, y as usize);
                blend_pixel(&mut image.data[row + x as usize * 4..], bgra, alpha);
            }
        }
    }
}

fn point_to_segment_dist(p: CanvasPoint, a: CanvasPoint, b: CanvasPoint) -> f32 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let ab_len_sq = abx * abx + aby * aby;
    if ab_len_sq <= 1e-6 {
        (p.x - a.x).hypot(p.y - a.y)
    } else {
        let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / ab_len_sq).clamp(0.0, 1.0);
        let cx = a.x + abx * t;
        let cy = a.y + aby * t;
        (p.x - cx).hypot(p.y - cy)
    }
}

fn blend_pixel(dst: &mut [u8], bgra: [u8; 4], alpha: f32) {
    if alpha >= 1.0 {
        dst[..4].copy_from_slice(&bgra);
    } else {
        let inv = 1.0 - alpha;
        dst[0] = (bgra[0] as f32 * alpha + dst[0] as f32 * inv)
            .round()
            .clamp(0.0, 255.0) as u8;
        dst[1] = (bgra[1] as f32 * alpha + dst[1] as f32 * inv)
            .round()
            .clamp(0.0, 255.0) as u8;
        dst[2] = (bgra[2] as f32 * alpha + dst[2] as f32 * inv)
            .round()
            .clamp(0.0, 255.0) as u8;
        dst[3] = 255;
    }
}
