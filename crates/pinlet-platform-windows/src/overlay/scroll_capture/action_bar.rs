//! Floating bottom action bar for scrolling screenshots (`WDA_EXCLUDEFROMCAPTURE`).

use std::{cell::RefCell, rc::Rc, sync::Arc};

use pinlet_core::{
    geometry::{MonitorInfo, PhysSize, ScreenRect},
    scroll_capture::{place_action_bar, ScrollCaptureAction, CHROME_GAP_DIP},
};
use pinlet_ui::{Brush, Color, Painter, PointF, RectF, TextAlign, TextStyle};
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::WindowsAndMessaging::{
            SetWindowDisplayAffinity, ShowWindow, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE,
            WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEMOVE, WNDCLASS_STYLES, WS_EX_NOACTIVATE,
            WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

use crate::{
    gfx::{GfxDevice, WindowSurface},
    system::locale,
    win_util::{
        lparam::{get_x_lparam, get_y_lparam},
        raii::OwnedHwnd,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
    },
};

const BAR_H_DIP: f32 = 40.0;
const BTN_H_DIP: f32 = 28.0;
const BAR_PAD_X_DIP: f32 = 8.0;
const BTN_GAP_DIP: f32 = 6.0;
const COPY_W_DIP: f32 = 72.0;
const SAVE_W_DIP: f32 = 76.0;
const PIN_W_DIP: f32 = 122.0;
const CANCEL_W_DIP: f32 = 104.0;

static BAR_CLASS: WindowClass =
    WindowClass::new("Pinlet.ScrollActionBar", WNDCLASS_STYLES(0)).with_arrow_cursor();

struct BarState {
    scale: f32,
    hover: Option<ScrollCaptureAction>,
    clicked: Option<ScrollCaptureAction>,
    dirty: bool,
}

impl BarState {
    fn dip_size() -> (f32, f32) {
        let w = BAR_PAD_X_DIP * 2.0
            + COPY_W_DIP
            + SAVE_W_DIP
            + PIN_W_DIP
            + CANCEL_W_DIP
            + BTN_GAP_DIP * 3.0;
        (w, BAR_H_DIP)
    }

    fn buttons() -> [(ScrollCaptureAction, RectF); 4] {
        let btn_y = (BAR_H_DIP - BTN_H_DIP) * 0.5;
        let x0 = BAR_PAD_X_DIP;
        let x1 = x0 + COPY_W_DIP + BTN_GAP_DIP;
        let x2 = x1 + SAVE_W_DIP + BTN_GAP_DIP;
        let x3 = x2 + PIN_W_DIP + BTN_GAP_DIP;
        [
            (
                ScrollCaptureAction::Copy,
                RectF::new(x0, btn_y, COPY_W_DIP, BTN_H_DIP),
            ),
            (
                ScrollCaptureAction::Save,
                RectF::new(x1, btn_y, SAVE_W_DIP, BTN_H_DIP),
            ),
            (
                ScrollCaptureAction::Pin,
                RectF::new(x2, btn_y, PIN_W_DIP, BTN_H_DIP),
            ),
            (
                ScrollCaptureAction::Cancel,
                RectF::new(x3, btn_y, CANCEL_W_DIP, BTN_H_DIP),
            ),
        ]
    }

    fn hit_test(pt: PointF) -> Option<ScrollCaptureAction> {
        Self::buttons()
            .into_iter()
            .find_map(|(action, rect)| rect.contains(pt).then_some(action))
    }
}

pub(super) struct ScrollActionBar {
    surface: WindowSurface,
    state: Rc<RefCell<BarState>>,
    accent: Color,
    _window: Rc<OwnedHwnd>,
}

impl ScrollActionBar {
    pub(super) fn open(
        selection: ScreenRect,
        monitor: &MonitorInfo,
        accent: Color,
        gfx: &Arc<GfxDevice>,
    ) -> Result<Self> {
        let scale = monitor.scale.max(0.5);
        let (w_dip, h_dip) = BarState::dip_size();
        let phys_size = PhysSize::new(
            (w_dip * scale).ceil().max(16.0) as u32,
            (h_dip * scale).ceil().max(16.0) as u32,
        );
        let gap_px = (CHROME_GAP_DIP * scale).round() as i32;
        let frame = place_action_bar(selection, phys_size, monitor.bounds, gap_px);
        let state = Rc::new(RefCell::new(BarState {
            scale,
            hover: None,
            clicked: None,
            dirty: false,
        }));
        let window = Rc::new(BAR_CLASS.create(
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
            BarProcedure {
                state: Rc::clone(&state),
            },
        )?);
        let hwnd = window
            .as_raw()
            .ok_or_else(windows::core::Error::from_thread)?;
        // SAFETY: Unconditionally excludes the scroll action bar from screen capture.
        let _ = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) };

        let mut surface = WindowSurface::new(Rc::clone(&window), Arc::clone(gfx), frame.size())?;
        render_bar(&mut surface, &state.borrow(), accent)?;
        // SAFETY: Shows the non-activating bottom action bar after rendering its first frame.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        Ok(Self {
            surface,
            state,
            accent,
            _window: window,
        })
    }

    pub(super) fn poll_action(&mut self) -> Option<ScrollCaptureAction> {
        let (clicked, dirty) = {
            let mut st = self.state.borrow_mut();
            (st.clicked.take(), std::mem::take(&mut st.dirty))
        };
        if dirty {
            let _ = render_bar(&mut self.surface, &self.state.borrow(), self.accent);
        }
        clicked
    }

    pub(super) fn request_cancel(&self) {
        self.state.borrow_mut().clicked = Some(ScrollCaptureAction::Cancel);
    }
}

struct BarProcedure {
    state: Rc<RefCell<BarState>>,
}

impl WindowProcedure for BarProcedure {
    fn message(
        &mut self,
        _window: HWND,
        message: u32,
        _wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_MOUSEMOVE => {
                let mut st = self.state.borrow_mut();
                let pt = PointF::new(
                    get_x_lparam(lparam) as f32 / st.scale,
                    get_y_lparam(lparam) as f32 / st.scale,
                );
                let next = BarState::hit_test(pt);
                if st.hover != next {
                    st.hover = next;
                    st.dirty = true;
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let mut st = self.state.borrow_mut();
                let pt = PointF::new(
                    get_x_lparam(lparam) as f32 / st.scale,
                    get_y_lparam(lparam) as f32 / st.scale,
                );
                if let Some(action) = BarState::hit_test(pt) {
                    st.clicked = Some(action);
                }
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            _ => None,
        }
    }
}

fn render_bar(surface: &mut WindowSurface, st: &BarState, accent: Color) -> Result<()> {
    let (w, h) = BarState::dip_size();
    let bounds = RectF::new(0.0, 0.0, w, h);
    let mut draw = surface.begin_draw()?;
    let mut painter = draw.painter();
    painter.clear(Color::TRANSPARENT);

    painter.fill_rounded_rect(
        bounds,
        11.0,
        &Brush::Solid(Color {
            r: 0.08,
            g: 0.09,
            b: 0.12,
            a: 0.94,
        }),
    );
    painter.stroke_rounded_rect(
        bounds.inset(0.5),
        11.0,
        1.0,
        &Brush::Solid(Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.18,
        }),
    );

    let s = locale::strings();
    for (action, rect) in BarState::buttons() {
        let hovered = st.hover == Some(action);
        let (bg, fg, label, weight) = match action {
            ScrollCaptureAction::Copy => (
                if hovered {
                    Color { a: 1.0, ..accent }
                } else {
                    Color { a: 0.88, ..accent }
                },
                Color::from_rgb8(255, 255, 255),
                s.scroll_copy,
                600,
            ),
            ScrollCaptureAction::Save => (
                if hovered {
                    Color {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.22,
                    }
                } else {
                    Color {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.11,
                    }
                },
                Color::from_rgb8(255, 255, 255),
                s.scroll_save,
                600,
            ),
            ScrollCaptureAction::Pin => (
                if hovered {
                    Color {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.22,
                    }
                } else {
                    Color {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.11,
                    }
                },
                Color::from_rgb8(255, 255, 255),
                s.scroll_pin,
                600,
            ),
            ScrollCaptureAction::Cancel => (
                if hovered {
                    Color {
                        r: 0.88,
                        g: 0.25,
                        b: 0.25,
                        a: 0.85,
                    }
                } else {
                    Color::TRANSPARENT
                },
                Color {
                    r: 0.88,
                    g: 0.90,
                    b: 0.94,
                    a: 1.0,
                },
                s.scroll_cancel,
                500,
            ),
        };
        if bg.a > 0.0 {
            painter.fill_rounded_rect(rect, 7.0, &Brush::Solid(bg));
        }
        let style = TextStyle {
            size_dip: 12.0,
            weight,
            color: fg,
            align: TextAlign::Center,
            wrap: false,
        };
        painter.draw_text(
            label,
            RectF::new(
                rect.x + 4.0,
                rect.y + (rect.h - 16.0) * 0.5,
                (rect.w - 8.0).max(0.0),
                18.0,
            ),
            &style,
        );
    }

    painter.finish()?;
    draw.end_draw()?;
    surface.present()
}
