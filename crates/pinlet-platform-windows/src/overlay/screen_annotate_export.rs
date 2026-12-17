//! Offscreen Direct2D WYSIWYG export and GPU mosaic texture synchronization for screen annotation.

use std::sync::Arc;

use pinlet_core::{
    geometry::{MonitorInfo, PhysSize, ScreenRect},
    image::CpuImage,
    screen_annotate::{
        apply_mosaics_to_single_monitor, mosaic_intersects_monitor, MosaicAnnotation,
        ScreenAnnotateState,
    },
};
use pinlet_platform::OverlayError;
use windows::{
    core::{Error, Interface, Result},
    Win32::{
        Foundation::E_UNEXPECTED,
        Graphics::{
            Direct2D::{
                Common::{
                    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
                },
                ID2D1Image, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET,
                D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
            },
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_DEFAULT,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                IDXGISurface,
            },
        },
    },
};

use crate::gfx::{read_bgra_texture, D2dPainter, FrameTexture, GfxDevice, TextCache};

use super::screen_annotate_render::draw_scene;

/// Synchronizes committed mosaic regions into shared GPU monitor textures so zooming and panning
/// stay pure GPU blits while undo/clear cleanly restores original pixels.
pub(super) fn sync_mosaic_textures(
    desktop: ScreenRect,
    committed: Vec<MosaicAnnotation>,
    applied_mosaics: &mut Vec<MosaicAnnotation>,
    frozen: &[(MonitorInfo, Arc<CpuImage>)],
    working_images: &mut Option<Vec<CpuImage>>,
    textures: &[FrameTexture],
) -> std::result::Result<(), OverlayError> {
    if committed == *applied_mosaics {
        return Ok(());
    }

    let prev = std::mem::replace(applied_mosaics, committed);
    if applied_mosaics.is_empty() {
        for (idx, (monitor, original)) in frozen.iter().enumerate() {
            if prev
                .iter()
                .any(|m| mosaic_intersects_monitor(desktop, monitor.bounds, m))
            {
                textures[idx].upload(original).map_err(gpu_error)?;
            }
        }
        *working_images = None;
        return Ok(());
    }

    let all_sources: Vec<(ScreenRect, &CpuImage)> = frozen
        .iter()
        .map(|(m, img)| (m.bounds, img.as_ref()))
        .collect();
    let mut next_working = Vec::with_capacity(frozen.len());
    for (idx, (monitor, original)) in frozen.iter().enumerate() {
        let touched_before = prev
            .iter()
            .any(|m| mosaic_intersects_monitor(desktop, monitor.bounds, m));
        let touched_now = applied_mosaics
            .iter()
            .any(|m| mosaic_intersects_monitor(desktop, monitor.bounds, m));
        if touched_now {
            let updated =
                apply_mosaics_to_single_monitor(desktop, &all_sources, idx, applied_mosaics);
            textures[idx].upload(&updated).map_err(gpu_error)?;
            next_working.push(updated);
        } else {
            if touched_before {
                textures[idx].upload(original).map_err(gpu_error)?;
            }
            next_working.push((**original).clone());
        }
    }
    *working_images = Some(next_working);
    Ok(())
}

/// Renders the exact WYSIWYG annotated view (including DirectWrite text notes, mosaics, eraser
/// strokes, and vector shapes in chronological order) into an opaque BGRA8 `CpuImage`.
pub(super) fn render_export_d2d(
    gfx: &Arc<GfxDevice>,
    target: ScreenRect,
    monitors: &[(MonitorInfo, Arc<CpuImage>)],
    textures: &[FrameTexture],
    original_textures: &[FrameTexture],
    state: &ScreenAnnotateState,
) -> Result<CpuImage> {
    let out_size = target.size();
    if out_size.is_empty() {
        return Ok(CpuImage::new_zeroed(PhysSize::default()));
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: out_size.w,
        Height: out_size.h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        ..Default::default()
    };
    let mut rt_texture = None;
    // SAFETY: Describes a valid single-subresource BGRA8 render-target texture on this device.
    unsafe {
        gfx.d3d_device()
            .CreateTexture2D(&desc, None, Some(&mut rt_texture))
    }?;
    let rt_texture =
        rt_texture.ok_or_else(|| Error::new(E_UNEXPECTED, "D3D11 returned no export texture"))?;

    // SAFETY: Creates an offscreen D2D device context from this live shared graphics device.
    let context = unsafe {
        gfx.d2d_device()
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
    }?;
    let mut text_cache = TextCache::new(gfx.dwrite_factory())?;
    let rt_surface: IDXGISurface = rt_texture.cast()?;

    let target_props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    };
    let source_props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_IGNORE,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    };

    gfx.with_resource_lock(|| -> Result<()> {
        // SAFETY: Both DXGI surfaces belong to this device; D2D resource lock is held.
        let target_bitmap =
            unsafe { context.CreateBitmapFromDxgiSurface(&rt_surface, Some(&target_props)) }?;
        let mut bitmaps = Vec::with_capacity(monitors.len());
        let mut orig_bitmaps = Vec::with_capacity(monitors.len());
        for ((monitor, _), (texture, orig_tex)) in monitors
            .iter()
            .zip(textures.iter().zip(original_textures.iter()))
        {
            let surface = texture.dxgi_surface()?;
            let orig_surface = orig_tex.dxgi_surface()?;
            // SAFETY: Source desktop textures belong to this device and stay alive through draw.
            let bitmap =
                unsafe { context.CreateBitmapFromDxgiSurface(&surface, Some(&source_props)) }?;
            // SAFETY: Original desktop texture belongs to this device and stays alive through draw.
            let orig_bitmap =
                unsafe { context.CreateBitmapFromDxgiSurface(&orig_surface, Some(&source_props)) }?;
            bitmaps.push((monitor.bounds, bitmap));
            orig_bitmaps.push((monitor.bounds, orig_bitmap));
        }
        let orig_sources: Vec<(ScreenRect, &CpuImage)> = monitors
            .iter()
            .map(|(m, img)| (m.bounds, img.as_ref()))
            .collect();

        // SAFETY: Binds the offscreen render target at 96 DPI (1 DIP == 1 physical pixel) and draws.
        unsafe {
            context.SetTarget(&target_bitmap);
            context.SetDpi(96.0, 96.0);
            context.BeginDraw();
        }
        let mut painter = D2dPainter::new(&context, &mut text_cache, 96.0);
        draw_scene(
            &mut painter,
            target,
            &bitmaps,
            &orig_bitmaps,
            &orig_sources,
            &orig_sources,
            state,
            None,
        );
        let paint_result = painter.finish();
        // SAFETY: Balances BeginDraw on this offscreen context and releases the target reference.
        let end_result = unsafe { context.EndDraw(None, None) };
        // SAFETY: Unbinds the render target before staging readback.
        unsafe { context.SetTarget(None::<&ID2D1Image>) };
        paint_result?;
        end_result
    })?;

    // SAFETY: EndDraw finished and unbound the render target; texture pixels are fully defined.
    let mut image = unsafe { read_bgra_texture(gfx, &rt_texture, None) }?;
    force_opaque_alpha(&mut image);
    Ok(image)
}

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

fn gpu_error(error: windows::core::Error) -> OverlayError {
    OverlayError::Gpu(error.to_string())
}

#[cfg(test)]
mod tests {
    use pinlet_core::{
        geometry::{MonitorId, MonitorInfo, PhysSize, ScreenRect},
        screen_annotate::{
            AnnotateColor, AnnotationTool, CanvasPoint, CanvasRect, ScreenAnnotateState,
            StrokeWidth, Viewport,
        },
    };

    use super::*;
    use crate::overlay::screen_annotate_state::{
        clamp_dragged_popup_origin, compute_popup_layout, normalize_utf16_and_selection, POPUP_PAD,
    };

    #[test]
    fn popup_layout_aligns_origin_and_clamps_to_monitor_edges() {
        let monitor = ScreenRect::new(0, 0, 1920, 1080);
        let mut vp = Viewport::new(monitor);
        let layout = compute_popup_layout(
            monitor,
            &vp,
            CanvasRect::new(200.0, 150.0, 260.0, 80.0),
            StrokeWidth::Medium.font_size_px(),
        );
        assert_eq!(layout.popup_frame.x, 200 - POPUP_PAD);
        assert_eq!(layout.popup_frame.y, 150 - POPUP_PAD);
        assert_eq!(layout.edit_width, 260);
        assert_eq!(layout.font_height_px, 28);
        assert!((layout.origin_img.x - 200.0).abs() < 1e-3);
        assert!((layout.origin_img.y - 150.0).abs() < 1e-3);
        assert!((layout.box_width_img - 260.0).abs() < 1e-3);

        assert!(vp.zoom_at(CanvasPoint::new(0.0, 0.0), 2.0));
        let zoomed = compute_popup_layout(
            monitor,
            &vp,
            CanvasRect::new(100.0, 80.0, 150.0, 60.0),
            StrokeWidth::Thin.font_size_px(),
        );
        assert_eq!(zoomed.font_height_px, 36);
        assert_eq!(zoomed.edit_width, 300);
        assert!((zoomed.box_width_img - 150.0).abs() < 1e-3);

        let edge = compute_popup_layout(
            monitor,
            &Viewport::new(monitor),
            CanvasRect::new(1900.0, 1060.0, 260.0, 80.0),
            StrokeWidth::Thick.font_size_px(),
        );
        assert!(monitor.contains_rect(&edge.popup_frame));
        assert!((edge.origin_img.x - (edge.popup_frame.x + POPUP_PAD) as f32).abs() < 1e-3);
    }

    #[test]
    fn transparent_text_popup_drag_clamping_and_utf16_selection_normalization() {
        let bounds = ScreenRect::new(0, 0, 1920, 1080);
        assert_eq!(
            clamp_dragged_popup_origin(bounds, -50, -20, 200, 80),
            (0, 0)
        );
        assert_eq!(
            clamp_dragged_popup_origin(bounds, 1850, 1050, 200, 80),
            (1720, 1000)
        );
        assert_eq!(
            clamp_dragged_popup_origin(bounds, 400, 300, 200, 80),
            (400, 300)
        );

        let raw: Vec<u16> = "你好\r\n世界\r\n".encode_utf16().collect();
        // Raw indices: '你'=0, '好'=1, '\r'=2, '\n'=3, '世'=4, '界'=5, '\r'=6, '\n'=7, end=8.
        let (text, s0, s1) = normalize_utf16_and_selection(&raw, 4, 8);
        assert_eq!(text, "你好\n世界\n");
        assert_eq!((s0, s1), (3, 6));
    }

    #[test]
    fn d2d_offscreen_export_renders_multiline_cjk_text_and_eraser_restores_background() {
        let Ok(gfx) = GfxDevice::acquire() else {
            return;
        };
        let bounds = ScreenRect::new(0, 0, 320, 160);
        let mut base = CpuImage::new_zeroed(PhysSize::new(320, 160));
        for px in base.data.as_chunks_mut::<4>().0 {
            *px = [0x10, 0x10, 0x10, 0xff];
        }
        let tex = FrameTexture::from_image(Arc::clone(&gfx), &base).expect("texture created");
        let orig_tex = FrameTexture::from_image(Arc::clone(&gfx), &base).expect("orig texture");
        let monitor = MonitorInfo {
            id: MonitorId(1),
            name: "Test".into(),
            bounds,
            work_area: bounds,
            dpi: 96,
            scale: 1.0,
            is_primary: true,
            refresh_hz: 60.0,
        };
        let mut state = ScreenAnnotateState::new(bounds);
        state.set_color(AnnotateColor::Red);
        state.set_width(StrokeWidth::Medium);
        assert!(state.commit_text_note(
            CanvasPoint::new(16.0, 16.0),
            260.0,
            "Pinlet 文本框\n第二行测试",
        ));

        let exported = render_export_d2d(
            &gfx,
            bounds,
            &[(monitor.clone(), Arc::new(base.clone()))],
            std::slice::from_ref(&tex),
            std::slice::from_ref(&orig_tex),
            &state,
        )
        .expect("d2d export");
        assert_eq!(exported.size, PhysSize::new(320, 160));
        assert!(exported
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .all(|px| px[3] == 0xff));
        let count_red = |img: &CpuImage, y_range: std::ops::Range<usize>| {
            img.data
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .filter(|&(idx, px)| {
                    let y = idx / 320;
                    y_range.contains(&y) && px[2] > 160 && px[0] < 120
                })
                .count()
        };
        let red_pixels_top = count_red(&exported, 16..52);
        let red_pixels_bottom = count_red(&exported, 52..110);
        assert!(
            red_pixels_top > 20,
            "top line glyphs missing: {red_pixels_top}"
        );
        assert!(
            red_pixels_bottom > 20,
            "second line glyphs missing: {red_pixels_bottom}"
        );

        // Erase across the entire top line using Thick eraser -> top-line red pixels restored to background!
        state.set_tool(AnnotationTool::Eraser);
        state.set_width(StrokeWidth::Thick);
        state.begin_annotation_screen(CanvasPoint::new(10.0, 34.0));
        state.update_annotation_screen(CanvasPoint::new(280.0, 34.0));
        assert!(state.finish_annotation());

        let erased = render_export_d2d(
            &gfx,
            bounds,
            &[(monitor, Arc::new(base))],
            &[tex],
            &[orig_tex],
            &state,
        )
        .expect("d2d export after eraser");
        assert_eq!(count_red(&erased, 18..50), 0);
        assert!(count_red(&erased, 52..110) > 20);
    }
}
