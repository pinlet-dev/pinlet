//! Lightweight freehand annotation layer for pinned static widgets.

use pinlet_core::image::CpuImage;
use pinlet_ui::{Brush, Color, Painter, PointF, RectF, TextAlign, TextStyle};

#[derive(Default)]
pub(crate) struct AnnotationCanvas {
    pub active: bool,
    strokes: Vec<Vec<(f32, f32)>>,
    current: Option<Vec<(f32, f32)>>,
}

impl AnnotationCanvas {
    pub fn toggle(&mut self) -> bool {
        self.active = !self.active;
        if !self.active {
            self.finish_stroke();
        }
        self.active
    }

    pub fn exit(&mut self) {
        self.active = false;
        self.finish_stroke();
    }

    pub fn begin_stroke(&mut self, nx: f32, ny: f32) {
        if !self.active {
            return;
        }
        self.current = Some(vec![(nx.clamp(0.0, 1.0), ny.clamp(0.0, 1.0))]);
    }

    pub fn push_point(&mut self, nx: f32, ny: f32) {
        if let Some(stroke) = &mut self.current {
            let pt = (nx.clamp(0.0, 1.0), ny.clamp(0.0, 1.0));
            if stroke
                .last()
                .is_none_or(|&(lx, ly)| (lx - pt.0).abs() > 0.001 || (ly - pt.1).abs() > 0.001)
            {
                stroke.push(pt);
            }
        }
    }

    pub fn finish_stroke(&mut self) {
        if let Some(stroke) = self.current.take() {
            if !stroke.is_empty() {
                self.strokes.push(stroke);
            }
        }
    }

    pub fn undo(&mut self) -> bool {
        if self.current.take().is_some() {
            return true;
        }
        self.strokes.pop().is_some()
    }

    pub fn has_strokes(&self) -> bool {
        !self.strokes.is_empty() || self.current.is_some()
    }

    pub fn draw(&self, painter: &mut dyn Painter, bounds: RectF) {
        let stroke_brush = Brush::Solid(Color::from_rgb8(0xef, 0x44, 0x44));
        for stroke in self.strokes.iter().chain(self.current.iter()) {
            draw_polyline(painter, bounds, stroke, &stroke_brush);
        }
        if self.active {
            let border = Brush::Solid(Color::from_rgb8(0x00, 0xe5, 0xff));
            let line = (2.0 / painter.dpi_scale()).max(1.5);
            painter.stroke_rounded_rect(bounds.inset(line * 0.5), 4.0, line, &border);
            let label = crate::system::locale::strings().annotating_badge;
            let style = TextStyle {
                size_dip: 11.0,
                weight: 600,
                color: Color::from_rgb8(255, 255, 255),
                align: TextAlign::Center,
                wrap: false,
            };
            let max_w = (bounds.w - 8.0).max(0.0);
            let (tw, _) = painter.measure_text(label, max_w, &style);
            let bw = (tw + 12.0).min(max_w);
            let rect = RectF::new(
                (bounds.w - bw - 4.0).max(0.0),
                4.0,
                bw,
                19.0_f32.min(bounds.h),
            );
            painter.fill_rounded_rect(
                rect,
                5.0,
                &Brush::Solid(Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.82,
                }),
            );
            painter.draw_text(label, rect, &style);
        }
    }

    pub fn rasterize_onto(&self, image: &mut CpuImage) {
        if !self.has_strokes() || image.size.is_empty() {
            return;
        }
        let w = image.size.w as f32;
        let h = image.size.h as f32;
        for stroke in self.strokes.iter().chain(self.current.iter()) {
            for pair in stroke.windows(2) {
                let (x0, y0) = (pair[0].0 * w, pair[0].1 * h);
                let (x1, y1) = (pair[1].0 * w, pair[1].1 * h);
                draw_bgra_segment(image, x0, y0, x1, y1, [0x44, 0x44, 0xef, 0xff]);
            }
            if stroke.len() == 1 {
                let (x, y) = (stroke[0].0 * w, stroke[0].1 * h);
                draw_bgra_disc(image, x as i32, y as i32, 2, [0x44, 0x44, 0xef, 0xff]);
            }
        }
    }
}

fn draw_polyline(painter: &mut dyn Painter, bounds: RectF, pts: &[(f32, f32)], brush: &Brush) {
    let to_pt =
        |(nx, ny): (f32, f32)| PointF::new(bounds.x + nx * bounds.w, bounds.y + ny * bounds.h);
    if pts.len() == 1 {
        let p = to_pt(pts[0]);
        painter.fill_rounded_rect(RectF::new(p.x - 1.5, p.y - 1.5, 3.0, 3.0), 1.5, brush);
        return;
    }
    for pair in pts.windows(2) {
        painter.stroke_line(to_pt(pair[0]), to_pt(pair[1]), 2.5, brush);
    }
}

fn draw_bgra_segment(image: &mut CpuImage, x0: f32, y0: f32, x1: f32, y1: f32, bgra: [u8; 4]) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let steps = dx.abs().max(dy.abs()).ceil().max(1.0) as i32;
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let x = (x0 + dx * t).round() as i32;
        let y = (y0 + dy * t).round() as i32;
        draw_bgra_disc(image, x, y, 2, bgra);
    }
}

fn draw_bgra_disc(image: &mut CpuImage, cx: i32, cy: i32, radius: i32, bgra: [u8; 4]) {
    let w = image.size.w as i32;
    let h = image.size.h as i32;
    let stride = image.stride;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dy * dy > radius * radius {
                continue;
            }
            let x = cx + dx;
            let y = cy + dy;
            if x >= 0 && y >= 0 && x < w && y < h {
                let offset = y as usize * stride + x as usize * 4;
                if offset + 4 <= image.data.len() {
                    image.data[offset..offset + 4].copy_from_slice(&bgra);
                }
            }
        }
    }
}
