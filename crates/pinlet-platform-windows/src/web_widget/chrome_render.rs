use std::time::{Duration, Instant};

use pinlet_core::{web::portal::DegradeReason, widget::SourceHealth};
use pinlet_ui::painter::{Brush, Color, Painter, PointF, RectF, TextAlign, TextStyle};
use windows::core::Result;

use crate::{gfx::WindowSurface, runtime::animation::FrameCadence};

const GLOW_TIME: Duration = Duration::from_millis(120);

pub(super) struct Glow {
    color: Color,
    target: f32,
    transition: Option<GlowTransition>,
}

struct GlowTransition {
    started: Instant,
    from: f32,
    cadence: FrameCadence,
}

impl Default for Glow {
    fn default() -> Self {
        Self {
            color: Color::from_rgb8(0, 229, 255),
            target: 0.0,
            transition: None,
        }
    }
}

impl Glow {
    pub fn set_color(&mut self, hex: &str) -> bool {
        let rgb = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x00e5ff);
        let [_, r, g, b] = rgb.to_be_bytes();
        let color = Color::from_rgb8(r, g, b);
        let changed = color != self.color;
        self.color = color;
        changed
    }

    pub fn set(&mut self, active: bool, now: Instant, animate: bool) {
        let from = self.color_at(now).a;
        self.target = if active { 1.0 } else { 0.0 };
        self.transition = (animate && from != self.target).then(|| {
            let mut cadence = FrameCadence::new(now, 60.0);
            cadence.advance(now);
            GlowTransition {
                started: now,
                from,
                cadence,
            }
        });
    }

    pub fn color_at(&self, now: Instant) -> Color {
        let a = self.transition.as_ref().map_or(self.target, |transition| {
            let from = transition.from;
            let t = (now
                .saturating_duration_since(transition.started)
                .as_secs_f32()
                / GLOW_TIME.as_secs_f32())
            .min(1.0);
            from + (self.target - from) * t
        });
        Color { a, ..self.color }
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.transition.as_ref().map(|transition| {
            transition
                .cadence
                .deadline()
                .min(transition.started + GLOW_TIME)
        })
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        if self.deadline().is_none_or(|next| now < next) {
            return false;
        }
        if let Some(transition) = &mut self.transition {
            if now >= transition.started + GLOW_TIME {
                self.transition = None;
            } else {
                transition.cadence.advance(now);
            }
        }
        true
    }
}

pub(super) struct ChromeState<'a> {
    pub hovered: bool,
    pub loading: bool,
    pub health: &'a SourceHealth,
    pub degrade: Option<DegradeReason>,
    pub glow: Color,
}

pub(super) fn draw(surface: &mut WindowSurface, state: &ChromeState<'_>) -> Result<()> {
    let ChromeState {
        hovered,
        loading,
        health,
        degrade,
        glow,
    } = *state;
    let size = surface.size();
    let mut frame = surface.begin_draw()?;
    let mut painter = frame.painter();
    let scale = painter.dpi_scale();
    let width = size.w as f32 / scale;
    let height = size.h as f32 / scale;
    let rect = RectF {
        x: 0.0,
        y: 0.0,
        w: width,
        h: height,
    };
    painter.clear(Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    });
    if loading {
        painter.fill_rect(rect, &black(0.25));
    }
    if glow.a > 0.0 {
        draw_glow(&mut painter, width, height, glow);
    } else if hovered {
        let pixel = 1.0 / scale;
        painter.stroke_rounded_rect(
            RectF {
                x: pixel * 0.5,
                y: pixel * 0.5,
                w: width - pixel,
                h: height - pixel,
            },
            3.0,
            pixel,
            &Brush::Solid(Color {
                r: 0.30,
                g: 0.55,
                b: 1.0,
                a: 0.85,
            }),
        );
    }
    let s = crate::system::locale::strings();
    let badge = if loading {
        Some(s.loading)
    } else if *health != SourceHealth::Ok {
        Some(s.page_unavailable)
    } else if degrade.is_some() {
        Some(s.reduced_quality)
    } else {
        None
    };
    if let Some(label) = badge {
        let style = TextStyle {
            size_dip: 11.0,
            weight: 600,
            color: Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
            align: TextAlign::Center,
            wrap: false,
        };
        let max_width = (width - 8.0).max(0.0);
        let (text_width, _) = painter.measure_text(label, max_width, &style);
        let badge_w = (text_width + 12.0).min(max_width);
        let badge_h = 19.0_f32.min(height);
        let bounds = RectF {
            x: (width - badge_w - 4.0).max(0.0),
            y: 4.0,
            w: badge_w,
            h: badge_h,
        };
        painter.fill_rounded_rect(bounds, 5.0, &black(0.80));
        painter.draw_text(label, bounds, &style);
    }
    painter.finish()?;
    frame.end_draw()?;
    surface.present()
}

fn black(alpha: f32) -> Brush {
    Brush::Solid(Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: alpha,
    })
}

fn draw_glow(painter: &mut dyn Painter, width: f32, height: f32, color: Color) {
    if width < 3.0 || height < 3.0 {
        return;
    }
    let fade = 10.0_f32.min(width * 0.5).min(height * 0.5);
    let light = Color {
        a: color.a * 0.35,
        ..color
    };
    let clear = Color { a: 0.0, ..color };
    for (rect, from, to) in [
        (
            RectF::new(0.0, 0.0, width, fade),
            PointF::new(0.0, 0.0),
            PointF::new(0.0, fade),
        ),
        (
            RectF::new(0.0, height - fade, width, fade),
            PointF::new(0.0, height),
            PointF::new(0.0, height - fade),
        ),
        (
            RectF::new(0.0, fade, fade, height - 2.0 * fade),
            PointF::new(0.0, fade),
            PointF::new(fade, fade),
        ),
        (
            RectF::new(width - fade, fade, fade, height - 2.0 * fade),
            PointF::new(width, fade),
            PointF::new(width - fade, fade),
        ),
    ] {
        painter.fill_rect(
            rect,
            &Brush::LinearGradient {
                from,
                to,
                stops: vec![(0.0, light), (1.0, clear)],
            },
        );
    }
    painter.stroke_rounded_rect(
        RectF::new(1.0, 1.0, width - 2.0, height - 2.0),
        4.0,
        2.0,
        &Brush::Solid(color),
    );
    if width >= 42.0 && height >= 42.0 {
        let grips = Brush::Solid(Color {
            a: color.a * 0.8,
            ..color
        });
        for x in [4.0, width * 0.5 - 5.0, width - 14.0] {
            painter.fill_rounded_rect(RectF::new(x, 0.0, 10.0, 3.0), 1.0, &grips);
            painter.fill_rounded_rect(RectF::new(x, height - 3.0, 10.0, 3.0), 1.0, &grips);
        }
        for x in [0.0, width - 3.0] {
            painter.fill_rounded_rect(RectF::new(x, height * 0.5 - 5.0, 3.0, 10.0), 1.0, &grips);
        }
    }
}
