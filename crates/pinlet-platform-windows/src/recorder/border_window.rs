//! Click-through red capture border frame with unconditional WDA_EXCLUDEFROMCAPTURE.

use std::{rc::Rc, sync::Arc};

use pinlet_core::geometry::ScreenRect;
use pinlet_ui::{Brush, Color, Painter, RectF};
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::WindowsAndMessaging::{
            SetWindowDisplayAffinity, ShowWindow, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE,
            WM_ERASEBKGND, WNDCLASS_STYLES, WS_EX_LAYERED, WS_EX_NOACTIVATE,
            WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
            WS_POPUP,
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

const BORDER_PAD_PX: i32 = 3;
static BORDER_CLASS: WindowClass = WindowClass::new("Pinlet.RecBorder", WNDCLASS_STYLES(0));

pub(super) struct RecordingBorderWindow {
    surface: WindowSurface,
    _window: Rc<OwnedHwnd>,
}

impl RecordingBorderWindow {
    pub(super) fn open(region: ScreenRect, monitor_bounds: ScreenRect) -> Result<Self> {
        let frame = expanded_border_rect(region, monitor_bounds);
        let window = Rc::new(BORDER_CLASS.create(
            WindowOptions {
                title: "",
                frame,
                style: WS_POPUP,
                extended_style: WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_LAYERED
                    | WS_EX_NOREDIRECTIONBITMAP,
                owner: None,
            },
            BorderProcedure,
        )?);
        let hwnd = window
            .as_raw()
            .ok_or_else(windows::core::Error::from_thread)?;
        // SAFETY: Unconditionally excludes the recording border from WGC/screen capture.
        let _ = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) };

        let gfx = GfxDevice::acquire()?;
        let mut surface = WindowSurface::new(Rc::clone(&window), Arc::clone(&gfx), frame.size())?;
        draw_border(&mut surface, false)?;
        // SAFETY: Displays the non-activating border popup after its first frame is presented.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        Ok(Self {
            surface,
            _window: window,
        })
    }

    pub(super) fn set_paused(&mut self, paused: bool) {
        let _ = draw_border(&mut self.surface, paused);
    }
}

fn expanded_border_rect(region: ScreenRect, monitor: ScreenRect) -> ScreenRect {
    let pad = i64::from(BORDER_PAD_PX);
    let x = i64::from(region.x)
        .saturating_sub(pad)
        .max(i64::from(monitor.x));
    let y = i64::from(region.y)
        .saturating_sub(pad)
        .max(i64::from(monitor.y));
    let right = region.right().saturating_add(pad).min(monitor.right());
    let bottom = region.bottom().saturating_add(pad).min(monitor.bottom());
    let w = u32::try_from(right - x).unwrap_or(region.w).max(4);
    let h = u32::try_from(bottom - y).unwrap_or(region.h).max(4);
    ScreenRect::new(x as i32, y as i32, w, h)
}

fn draw_border(surface: &mut WindowSurface, paused: bool) -> Result<()> {
    let size = surface.size();
    let mut draw = surface.begin_draw()?;
    let mut painter = draw.painter();
    let scale = painter.dpi_scale();
    let bounds = RectF::new(0.0, 0.0, size.w as f32 / scale, size.h as f32 / scale);
    painter.clear(Color::TRANSPARENT);
    let stroke = (2.0 / scale).max(1.5);
    let color = if paused {
        Color::from_rgb8(0xf5, 0x9e, 0x0b)
    } else {
        Color::from_rgb8(0xef, 0x44, 0x44)
    };
    painter.stroke_rounded_rect(
        bounds.inset(stroke * 0.5),
        2.0,
        stroke,
        &Brush::Solid(color),
    );
    painter.finish()?;
    draw.end_draw()?;
    surface.present()
}

struct BorderProcedure;

impl WindowProcedure for BorderProcedure {
    fn message(
        &mut self,
        _window: HWND,
        message: u32,
        _wparam: WPARAM,
        _lparam: LPARAM,
    ) -> Option<LRESULT> {
        (message == WM_ERASEBKGND).then_some(LRESULT(1))
    }
}
