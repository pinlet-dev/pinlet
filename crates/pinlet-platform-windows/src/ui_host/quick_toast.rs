//! Compact non-activating floating toast pill for quick copy confirmations (e.g. `#RRGGBB`).

use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use pinlet_core::geometry::{PhysSize, ScreenRect};
use pinlet_ui::{Brush, Color, Painter, RectF, TextAlign, TextStyle};
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::WindowsAndMessaging::{
            SetWindowDisplayAffinity, ShowWindow, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE,
            WM_ERASEBKGND, WNDCLASS_STYLES, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

use crate::{
    gfx::{GfxDevice, WindowSurface},
    win_util::{
        raii::OwnedHwnd,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
    },
};

use super::window;

const AUTO_DISMISS: Duration = Duration::from_millis(2000);
const PILL_HEIGHT_DIP: f32 = 38.0;
const BOTTOM_MARGIN_DIP: f32 = 28.0;

static QUICK_TOAST_CLASS: WindowClass =
    WindowClass::new("Pinlet.QuickToast", WNDCLASS_STYLES(0)).with_arrow_cursor();

pub(super) struct QuickToastWindow {
    _surface: WindowSurface,
    _window: Rc<OwnedHwnd>,
    dismiss_at: Instant,
}

impl QuickToastWindow {
    pub(super) fn open(text: &str, swatch: Option<[u8; 3]>) -> Result<Self> {
        let monitor = window::cursor_monitor()?;
        let scale = (monitor.dpi as f32 / 96.0).max(0.5);
        let char_count = text.chars().count() as f32;
        let extra = if swatch.is_some() { 24.0 } else { 8.0 };
        let w_dip = (char_count * 10.5 + 40.0 + extra).clamp(150.0, 380.0);
        let size = PhysSize::new(
            (w_dip * scale).ceil().max(16.0) as u32,
            (PILL_HEIGHT_DIP * scale).ceil().max(16.0) as u32,
        );
        let work = monitor.work_area;
        let margin = (BOTTOM_MARGIN_DIP * scale).round() as i32;
        let x = work.x + ((work.w.saturating_sub(size.w)) / 2) as i32;
        let y =
            (work.bottom() - i64::from(size.h) - i64::from(margin)).max(i64::from(work.y)) as i32;
        let frame = ScreenRect::new(x, y, size.w, size.h);

        let window = Rc::new(QUICK_TOAST_CLASS.create(
            WindowOptions {
                title: "",
                frame,
                style: WS_POPUP,
                extended_style: WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_NOREDIRECTIONBITMAP,
                owner: None,
            },
            ToastProc,
        )?);
        let hwnd = window
            .as_raw()
            .ok_or_else(windows::core::Error::from_thread)?;
        // SAFETY: Excludes the transient copy pill from screen captures.
        let _ = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) };
        let gfx = GfxDevice::acquire()?;
        let mut surface = WindowSurface::new(Rc::clone(&window), Arc::clone(&gfx), size)?;
        render_pill(&mut surface, w_dip, PILL_HEIGHT_DIP, text, swatch)?;
        // SAFETY: Shows the non-activating toast pill after presenting its frame.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        Ok(Self {
            _surface: surface,
            _window: window,
            dismiss_at: Instant::now() + AUTO_DISMISS,
        })
    }

    pub(super) fn tick(&self, now: Instant) -> Option<Instant> {
        (now < self.dismiss_at).then_some(self.dismiss_at)
    }
}

struct ToastProc;

impl WindowProcedure for ToastProc {
    fn message(&mut self, _: HWND, message: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        match message {
            WM_ERASEBKGND => Some(LRESULT(1)),
            _ => None,
        }
    }
}

fn render_pill(
    surface: &mut WindowSurface,
    w_dip: f32,
    h_dip: f32,
    text: &str,
    swatch: Option<[u8; 3]>,
) -> Result<()> {
    let bounds = RectF::new(0.0, 0.0, w_dip, h_dip);
    let mut draw = surface.begin_draw()?;
    let mut painter = draw.painter();
    painter.clear(Color::TRANSPARENT);

    let radius = h_dip * 0.5;
    painter.fill_rounded_rect(
        bounds,
        radius,
        &Brush::Solid(Color {
            r: 0.08,
            g: 0.10,
            b: 0.14,
            a: 0.95,
        }),
    );
    let border = match swatch {
        Some([r, g, b]) => Color {
            a: 0.65,
            ..Color::from_rgb8(r, g, b)
        },
        None => Color {
            r: 0.18,
            g: 0.78,
            b: 0.52,
            a: 0.65,
        },
    };
    painter.stroke_rounded_rect(bounds.inset(0.5), radius, 1.0, &Brush::Solid(border));

    let style = TextStyle {
        size_dip: 12.5,
        weight: 600,
        color: Color::from_rgb8(255, 255, 255),
        align: TextAlign::Left,
        wrap: false,
    };
    let (tw, th) = painter.measure_text(text, (w_dip - 40.0).max(40.0), &style);
    let swatch_w = if swatch.is_some() { 14.0 } else { 0.0 };
    let gap = if swatch.is_some() { 8.0 } else { 0.0 };
    let content_w = swatch_w + gap + tw;
    let start_x = ((w_dip - content_w) * 0.5).max(12.0);
    if let Some([r, g, b]) = swatch {
        let dot = RectF::new(start_x, (h_dip - 14.0) * 0.5, 14.0, 14.0);
        painter.fill_rounded_rect(dot, 4.0, &Brush::Solid(Color::from_rgb8(r, g, b)));
        painter.stroke_rounded_rect(
            dot,
            4.0,
            1.0,
            &Brush::Solid(Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.45,
            }),
        );
    }
    painter.draw_text(
        text,
        RectF::new(
            start_x + swatch_w + gap,
            (h_dip - th) * 0.5,
            (w_dip - (start_x + swatch_w + gap) - 10.0).max(0.0),
            th + 2.0,
        ),
        &style,
    );
    painter.finish()?;
    draw.end_draw()?;
    surface.present()
}
