use std::{rc::Rc, sync::Arc};

use pinlet_core::{geometry::PhysSize, image::CpuImage, widget::SourceHealth};
use pinlet_ui::{Brush, Color, Painter, PointF, RectF, TextAlign, TextStyle};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::ERROR_NOT_READY,
        Graphics::Direct2D::{
            ID2D1Bitmap1, D2D1_INTERPOLATION_MODE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            D2D1_INTERPOLATION_MODE_LINEAR, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
        },
    },
};

use crate::{
    gfx::{FrameTexture, GfxDevice, WindowSurface},
    overlay::annotate::AnnotationCanvas,
    runtime::dpi::dpi_scale,
    win_util::raii::OwnedHwnd,
};

const CORNER_DIP: f32 = 4.0;

pub(super) struct WidgetRenderer {
    image: Option<WidgetImage>,
    surface: WindowSurface,
    gfx: Arc<GfxDevice>,
    use_composition_clip: bool,
}

struct WidgetImage {
    bitmap: ID2D1Bitmap1,
    texture: Arc<FrameTexture>,
}

impl WidgetRenderer {
    pub(super) fn new(
        window: Rc<OwnedHwnd>,
        size: PhysSize,
        gfx: Arc<GfxDevice>,
        use_composition_clip: bool,
    ) -> Result<Self> {
        let surface = WindowSurface::new(window, Arc::clone(&gfx), size)?;
        Ok(Self {
            image: None,
            surface,
            gfx,
            use_composition_clip,
        })
    }

    pub(super) fn uses_device(&self, device: &Arc<GfxDevice>) -> bool {
        Arc::ptr_eq(&self.gfx, device)
    }

    pub(super) fn has_image(&self) -> bool {
        self.image.is_some()
    }

    pub(super) fn upload_image(&mut self, image: &CpuImage) -> Result<()> {
        self.bind_texture(Arc::new(FrameTexture::from_image(
            Arc::clone(&self.gfx),
            image,
        )?))
    }

    pub(super) fn bind_texture(&mut self, texture: Arc<FrameTexture>) -> Result<()> {
        if !self
            .image
            .as_ref()
            .is_some_and(|image| Arc::ptr_eq(&image.texture, &texture))
        {
            let bitmap = self.surface.desktop_bitmap(&texture)?;
            self.image = Some(WidgetImage { bitmap, texture });
        }
        Ok(())
    }

    pub(super) fn size(&self) -> PhysSize {
        self.surface.size()
    }

    pub(super) fn resize(&mut self, size: PhysSize) -> Result<()> {
        self.surface.resize(size)
    }

    pub(super) fn set_opacity(&self, opacity: f32) -> Result<()> {
        self.surface.set_opacity(opacity)
    }

    pub(super) fn read_image(&self) -> Result<CpuImage> {
        let image = self.image.as_ref().ok_or_else(|| {
            Error::new(ERROR_NOT_READY.to_hresult(), "The widget has no frame yet")
        })?;
        let mut pixels = image.texture.readback()?;
        for pixel in pixels.data.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        Ok(pixels)
    }

    pub(super) fn draw(
        &mut self,
        dpi: u32,
        interactive: bool,
        hovered: bool,
        window_monitor: bool,
        health: &SourceHealth,
        annotations: &AnnotationCanvas,
    ) -> Result<()> {
        let size = self.surface.size();
        if self.use_composition_clip {
            self.surface.set_rounded_clip(CORNER_DIP * dpi_scale(dpi))?;
        }

        let mut draw = self.surface.begin_draw()?;
        let mut painter = draw.painter();
        let scale = painter.dpi_scale();
        let bounds = RectF::new(0.0, 0.0, size.w as f32 / scale, size.h as f32 / scale);
        let mut zoom = 1.0;
        if let Some(image) = &self.image {
            let source_size = image.texture.size();
            let interpolation = interpolation(size, source_size, interactive);
            painter.draw_bitmap_with_interpolation(&image.bitmap, bounds, interpolation);
            if *health == SourceHealth::SourceClosed {
                painter.fill_rect(
                    bounds,
                    &Brush::Solid(Color {
                        a: 0.4,
                        ..Color::TRANSPARENT
                    }),
                );
            }
            zoom = size.w as f32 / source_size.w as f32;
        } else {
            painter.clear(Color::from_rgb8(0x14, 0x16, 0x1b));
        }
        if annotations.has_strokes() || annotations.active {
            annotations.draw(&mut painter, bounds);
        }
        if !annotations.active && (hovered || *health != SourceHealth::Ok) {
            draw_chrome(&mut painter, bounds, zoom, window_monitor, health);
        }
        painter.finish()?;
        draw.end_draw()?;
        self.surface.present()
    }
}

fn interpolation(size: PhysSize, source: PhysSize, interactive: bool) -> D2D1_INTERPOLATION_MODE {
    if size == source {
        D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
    } else if interactive {
        D2D1_INTERPOLATION_MODE_LINEAR
    } else {
        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
    }
}

fn draw_chrome(
    painter: &mut dyn Painter,
    bounds: RectF,
    zoom: f32,
    window_monitor: bool,
    health: &SourceHealth,
) {
    let s = crate::system::locale::strings();
    let label = match health {
        SourceHealth::Ok => None,
        SourceHealth::PausedByUser => Some(s.paused),
        SourceHealth::SourceMinimized => Some(s.minimized),
        SourceHealth::SourceClosed => Some(s.source_window_closed),
        SourceHealth::CaptureLost { .. } => Some(s.capture_paused),
        SourceHealth::Unsupported { .. } => Some(s.unavailable),
    };
    let accent = if label.is_some() {
        Color::from_rgb8(0xf8, 0xb5, 0x52)
    } else {
        Color::from_rgb8(0x4c, 0x8d, 0xff)
    };
    let line = 1.0 / painter.dpi_scale();
    let border = Brush::Solid(accent);
    let inset = line / 2.0;
    painter.stroke_rounded_rect(
        RectF::new(
            inset,
            inset,
            (bounds.w - line).max(0.0),
            (bounds.h - line).max(0.0),
        ),
        CORNER_DIP - inset,
        line,
        &border,
    );

    if window_monitor && *health == SourceHealth::SourceMinimized {
        draw_minimized_banner(painter, bounds, s.monitor_source_minimized_banner, accent);
        return;
    }

    let zoom_label;
    let label = match label {
        Some(label) => label,
        None => {
            zoom_label = format!("{:.0}%", 100.0 * zoom);
            &zoom_label
        }
    };
    let style = TextStyle {
        size_dip: 11.0,
        weight: 600,
        color: Color::from_rgb8(255, 255, 255),
        align: TextAlign::Left,
        wrap: false,
    };
    let gap = 4.0;
    let pad = 5.0;
    let available = bounds.w - 2.0 * (gap + pad);
    if available > 0.0 {
        let (text_w, text_h) = painter.measure_text(label, bounds.w, &style);
        let height = text_h + 2.0 * gap;
        if text_w <= available && height + 2.0 * gap <= bounds.h {
            let width = text_w + 2.0 * pad;
            let x = bounds.w - gap - width;
            let background = Brush::Solid(Color {
                a: 0.88,
                ..Color::from_rgb8(0x14, 0x16, 0x1b)
            });
            painter.fill_rounded_rect(RectF::new(x, gap, width, height), 4.0, &background);
            painter.draw_text(
                label,
                RectF::new(x + pad, 2.0 * gap, text_w, text_h),
                &style,
            );
            return;
        }
    }

    let radius = 2.0_f32.min(bounds.w.min(bounds.h) / 6.0);
    painter.fill_ellipse(
        PointF {
            x: bounds.w - 2.0 * radius,
            y: 2.0 * radius,
        },
        radius,
        radius,
        &border,
    );
}

fn draw_minimized_banner(painter: &mut dyn Painter, bounds: RectF, message: &str, accent: Color) {
    let margin = 6.0_f32.min(bounds.w * 0.05);
    let pad_x = 10.0;
    let pad_y = 6.0;
    let banner_w = (bounds.w - margin * 2.0).max(0.0);
    let max_text_w = (banner_w - pad_x * 2.0).max(0.0);
    if max_text_w < 24.0 || bounds.h < 28.0 {
        return;
    }
    let style = TextStyle {
        size_dip: 11.5,
        weight: 600,
        color: Color::from_rgb8(242, 243, 245),
        align: TextAlign::Center,
        wrap: true,
    };
    let (_, text_h) = painter.measure_text(message, max_text_w, &style);
    let banner_h = (text_h + pad_y * 2.0).min((bounds.h - margin * 2.0).max(20.0));
    let rect = RectF::new(margin, bounds.h - margin - banner_h, banner_w, banner_h);
    let backdrop = Brush::Solid(Color {
        a: 0.86,
        ..Color::from_rgb8(0x18, 0x1a, 0x20)
    });
    let border = Brush::Solid(Color { a: 0.65, ..accent });
    painter.fill_rounded_rect(rect, 6.0, &backdrop);
    painter.stroke_rounded_rect(rect.inset(0.5), 6.0, 1.0, &border);
    painter.draw_text(
        message,
        RectF::new(
            rect.x + pad_x,
            rect.y + ((rect.h - text_h) * 0.5).max(2.0),
            max_text_w,
            (rect.h - 4.0).max(12.0),
        ),
        &style,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_uses_both_dimensions_for_the_native_pixel_check() {
        let source = PhysSize::new(128, 64);
        let stretched = PhysSize::new(128, 96);
        assert_eq!(
            interpolation(source, source, true),
            D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
        );
        assert_eq!(
            interpolation(stretched, source, true),
            D2D1_INTERPOLATION_MODE_LINEAR
        );
        assert_eq!(
            interpolation(stretched, source, false),
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
        );
    }
}
