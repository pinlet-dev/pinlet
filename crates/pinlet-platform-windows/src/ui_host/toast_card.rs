//! Clickable bottom-right notification card for completed screenshots and screen recordings.

use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use pinlet_core::{
    controller::NotificationCard,
    geometry::{PhysSize, ScreenRect},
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

use super::{folder, window};

const AUTO_DISMISS: Duration = Duration::from_secs(7);
const CARD_WIDTH_DIP: f32 = 348.0;
const SCREENSHOT_HEIGHT_DIP: f32 = 88.0;
const RECORDING_HEIGHT_DIP: f32 = 112.0;
const MARGIN_DIP: f32 = 16.0;

static CARD_CLASS: WindowClass =
    WindowClass::new("Pinlet.ToastCard", WNDCLASS_STYLES(0)).with_arrow_cursor();

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum CardAction {
    Close,
    RevealFile,
    PlayVideo,
}

struct CardState {
    card: NotificationCard,
    scale: f32,
    hover: Option<CardAction>,
    hovered_any: bool,
    dismiss_at: Instant,
    dismissed: bool,
    dirty: bool,
    pending_action: Option<CardAction>,
}

impl CardState {
    fn dip_size(&self) -> (f32, f32) {
        let h = match self.card {
            NotificationCard::ScreenshotSaved { .. } => SCREENSHOT_HEIGHT_DIP,
            NotificationCard::RecordingSaved { .. } => RECORDING_HEIGHT_DIP,
        };
        (CARD_WIDTH_DIP, h)
    }

    fn close_rect(&self) -> RectF {
        let (w, _) = self.dip_size();
        RectF::new(w - 30.0, 8.0, 22.0, 22.0)
    }

    fn recording_buttons(&self) -> [(CardAction, RectF); 2] {
        let (w, h) = self.dip_size();
        let btn_h = 28.0;
        let btn_y = h - btn_h - 10.0;
        let btn_w = (w - 14.0 * 2.0 - 8.0) * 0.5;
        [
            (
                CardAction::RevealFile,
                RectF::new(14.0, btn_y, btn_w, btn_h),
            ),
            (
                CardAction::PlayVideo,
                RectF::new(14.0 + btn_w + 8.0, btn_y, btn_w, btn_h),
            ),
        ]
    }

    fn hit_test(&self, pt: PointF) -> Option<CardAction> {
        if self.close_rect().contains(pt) {
            return Some(CardAction::Close);
        }
        match self.card {
            NotificationCard::ScreenshotSaved { .. } => Some(CardAction::RevealFile),
            NotificationCard::RecordingSaved { .. } => self
                .recording_buttons()
                .into_iter()
                .find_map(|(action, rect)| rect.contains(pt).then_some(action)),
        }
    }

    fn file_path(&self) -> &PathBuf {
        match &self.card {
            NotificationCard::ScreenshotSaved { path }
            | NotificationCard::RecordingSaved { path } => path,
        }
    }
}

pub(super) struct NotificationCardWindow {
    surface: WindowSurface,
    _window: Rc<OwnedHwnd>,
    state: Rc<RefCell<CardState>>,
}

impl NotificationCardWindow {
    pub(super) fn open(card: NotificationCard) -> Result<Self> {
        let monitor = window::cursor_monitor()?;
        let scale = (monitor.dpi as f32 / 96.0).max(0.5);
        let state = Rc::new(RefCell::new(CardState {
            card,
            scale,
            hover: None,
            hovered_any: false,
            dismiss_at: Instant::now() + AUTO_DISMISS,
            dismissed: false,
            dirty: false,
            pending_action: None,
        }));
        let (w_dip, h_dip) = state.borrow().dip_size();
        let size = PhysSize::new(
            (w_dip * scale).round().max(16.0) as u32,
            (h_dip * scale).round().max(16.0) as u32,
        );
        let margin = (MARGIN_DIP * scale).round() as i32;
        let work = monitor.work_area;
        let frame = ScreenRect::new(
            (work.right() - i64::from(size.w) - i64::from(margin)).max(i64::from(work.x)) as i32,
            (work.bottom() - i64::from(size.h) - i64::from(margin)).max(i64::from(work.y)) as i32,
            size.w,
            size.h,
        );
        let window = Rc::new(CARD_CLASS.create(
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
            CardProcedure {
                state: Rc::clone(&state),
            },
        )?);
        let hwnd = window
            .as_raw()
            .ok_or_else(windows::core::Error::from_thread)?;
        // SAFETY: Excludes the completion card from screen captures unconditionally.
        let _ = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) };
        let gfx = GfxDevice::acquire()?;
        let mut surface = WindowSurface::new(Rc::clone(&window), Arc::clone(&gfx), size)?;
        render_card(&mut surface, &state.borrow())?;
        // SAFETY: Shows the non-activating notification popup after presenting its first frame.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        Ok(Self {
            surface,
            _window: window,
            state,
        })
    }

    /// Advances auto-dismiss and runs any clicked shell action. Returns `None` when closed.
    pub(super) fn tick(&mut self, now: Instant) -> Option<Instant> {
        let action = {
            let mut st = self.state.borrow_mut();
            if st.dirty {
                st.dirty = false;
                let _ = render_card(&mut self.surface, &st);
            }
            if let Some(action) = st.pending_action.take() {
                st.dismissed = true;
                Some((action, st.file_path().clone()))
            } else {
                None
            }
        };
        if let Some((action, path)) = action {
            match action {
                CardAction::Close => {}
                CardAction::RevealFile => {
                    let _ = folder::reveal_in_explorer(&path);
                }
                CardAction::PlayVideo => {
                    let _ = folder::open_with_default_app(&path);
                }
            }
            return None;
        }
        let st = self.state.borrow();
        if st.dismissed || (!st.hovered_any && now >= st.dismiss_at) {
            return None;
        }
        Some(if st.hovered_any {
            now + Duration::from_millis(250)
        } else {
            st.dismiss_at
        })
    }
}

struct CardProcedure {
    state: Rc<RefCell<CardState>>,
}

impl WindowProcedure for CardProcedure {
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
                let (w, h) = st.dip_size();
                st.hovered_any = pt.x >= 0.0 && pt.y >= 0.0 && pt.x <= w && pt.y <= h;
                if st.hovered_any {
                    st.dismiss_at = Instant::now() + AUTO_DISMISS;
                }
                let next = st.hit_test(pt);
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
                if let Some(action) = st.hit_test(pt) {
                    st.pending_action = Some(action);
                    st.dismissed = true;
                }
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            _ => None,
        }
    }
}

fn render_card(surface: &mut WindowSurface, st: &CardState) -> Result<()> {
    let (w, h) = st.dip_size();
    let bounds = RectF::new(0.0, 0.0, w, h);
    let mut draw = surface.begin_draw()?;
    let mut painter = draw.painter();
    painter.clear(Color::TRANSPARENT);

    painter.fill_rounded_rect(
        bounds,
        12.0,
        &Brush::Solid(Color {
            r: 0.09,
            g: 0.11,
            b: 0.14,
            a: 0.96,
        }),
    );
    let border_color = match st.card {
        NotificationCard::ScreenshotSaved { .. } => Color {
            r: 0.30,
            g: 0.55,
            b: 1.0,
            a: 0.55,
        },
        NotificationCard::RecordingSaved { .. } => Color {
            r: 0.16,
            g: 0.78,
            b: 0.52,
            a: 0.55,
        },
    };
    painter.stroke_rounded_rect(bounds.inset(0.5), 12.0, 1.0, &Brush::Solid(border_color));

    let s = locale::strings();
    let (title, path) = match &st.card {
        NotificationCard::ScreenshotSaved { path } => (s.screenshot_saved_title, path),
        NotificationCard::RecordingSaved { path } => (s.recording_saved_title, path),
    };
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let path_text = path.display().to_string();

    let title_style = TextStyle {
        size_dip: 13.0,
        weight: 600,
        color: Color::from_rgb8(255, 255, 255),
        align: TextAlign::Left,
        wrap: false,
    };
    painter.draw_text(title, RectF::new(14.0, 10.0, w - 50.0, 20.0), &title_style);

    let sub_style = TextStyle {
        size_dip: 11.5,
        weight: 500,
        color: Color {
            r: 0.80,
            g: 0.85,
            b: 0.92,
            a: 1.0,
        },
        align: TextAlign::Left,
        wrap: false,
    };
    painter.draw_text(
        &file_name,
        RectF::new(14.0, 32.0, w - 28.0, 18.0),
        &sub_style,
    );

    let dim_style = TextStyle {
        size_dip: 10.5,
        weight: 400,
        color: Color {
            r: 0.58,
            g: 0.64,
            b: 0.73,
            a: 1.0,
        },
        align: TextAlign::Left,
        wrap: false,
    };

    // Close button `×`.
    let close_rect = st.close_rect();
    if st.hover == Some(CardAction::Close) {
        painter.fill_rounded_rect(
            close_rect,
            6.0,
            &Brush::Solid(Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.16,
            }),
        );
    }
    painter.draw_text(
        "✕",
        RectF::new(close_rect.x, close_rect.y + 2.0, close_rect.w, 18.0),
        &TextStyle {
            size_dip: 11.0,
            weight: 600,
            color: Color {
                r: 0.85,
                g: 0.88,
                b: 0.93,
                a: 1.0,
            },
            align: TextAlign::Center,
            wrap: false,
        },
    );

    match st.card {
        NotificationCard::ScreenshotSaved { .. } => {
            let line = format!("{}  ·  {}", s.screenshot_saved_hint, path_text);
            painter.draw_text(&line, RectF::new(14.0, 54.0, w - 28.0, 20.0), &dim_style);
        }
        NotificationCard::RecordingSaved { .. } => {
            painter.draw_text(
                &path_text,
                RectF::new(14.0, 50.0, w - 28.0, 18.0),
                &dim_style,
            );
            let buttons = st.recording_buttons();
            for (action, rect) in buttons {
                let hovered = st.hover == Some(action);
                let (bg, label) = match action {
                    CardAction::RevealFile => (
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
                        s.open_folder_locate,
                    ),
                    CardAction::PlayVideo => (
                        if hovered {
                            Color::from_rgb8(0x25, 0x63, 0xeb)
                        } else {
                            Color::from_rgb8(0x3b, 0x82, 0xf6)
                        },
                        s.play_preview,
                    ),
                    CardAction::Close => continue,
                };
                painter.fill_rounded_rect(rect, 7.0, &Brush::Solid(bg));
                painter.draw_text(
                    label,
                    RectF::new(rect.x, rect.y + 5.0, rect.w, 18.0),
                    &TextStyle {
                        size_dip: 11.5,
                        weight: 600,
                        color: Color::from_rgb8(255, 255, 255),
                        align: TextAlign::Center,
                        wrap: false,
                    },
                );
            }
        }
    }

    painter.finish()?;
    draw.end_draw()?;
    surface.present()
}
