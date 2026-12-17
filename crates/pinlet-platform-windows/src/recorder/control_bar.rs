//! Minimal floating recording control bar (with unconditional WDA_EXCLUDEFROMCAPTURE).

use std::{cell::RefCell, rc::Rc, sync::Arc};

use pinlet_core::{
    controller::AppEvent,
    geometry::{PhysSize, ScreenRect},
    recording::{
        format_recording_timer, place_recording_bar, RecordingControlAction, RecordingMode,
        DEFAULT_BAR_GAP_PX,
    },
};
use pinlet_platform::EventSink;
use pinlet_ui::{Brush, Color, Painter, PointF, RectF, TextAlign, TextStyle};
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::WindowsAndMessaging::{
            SetWindowDisplayAffinity, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE,
            SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEMOVE,
            WNDCLASS_STYLES, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
            WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

use crate::{
    gfx::{GfxDevice, WindowSurface},
    win_util::{
        lparam::{get_x_lparam, get_y_lparam},
        raii::OwnedHwnd,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
    },
};

const BAR_HEIGHT_DIP: f32 = 38.0;
const EXPANDED_REGION_W: f32 = 246.0;
const EXPANDED_FULL_W: f32 = 278.0;
const COLLAPSED_FULL_W: f32 = 122.0;

static BAR_CLASS: WindowClass =
    WindowClass::new("Pinlet.RecBar", WNDCLASS_STYLES(0)).with_arrow_cursor();

struct BarState {
    mode: RecordingMode,
    monitor_bounds: ScreenRect,
    scale: f32,
    paused: bool,
    collapsed: bool,
    elapsed_ms: u64,
    hover: Option<RecordingControlAction>,
    dirty: bool,
}

impl BarState {
    fn dip_size(&self) -> (f32, f32) {
        let w = if self.mode.is_fullscreen() {
            if self.collapsed {
                COLLAPSED_FULL_W
            } else {
                EXPANDED_FULL_W
            }
        } else {
            EXPANDED_REGION_W
        };
        (w, BAR_HEIGHT_DIP)
    }

    fn phys_size(&self) -> PhysSize {
        let (w, h) = self.dip_size();
        PhysSize::new(
            (w * self.scale).round().max(16.0) as u32,
            (h * self.scale).round().max(16.0) as u32,
        )
    }

    fn frame(&self) -> ScreenRect {
        let gap = (DEFAULT_BAR_GAP_PX as f32 * self.scale).round() as i32;
        place_recording_bar(self.mode, self.monitor_bounds, self.phys_size(), gap)
    }

    fn buttons(&self) -> Vec<(RecordingControlAction, RectF)> {
        let (w, h) = self.dip_size();
        let btn_y = (h - 26.0) * 0.5;
        if self.mode.is_fullscreen() && self.collapsed {
            return vec![(
                RecordingControlAction::ToggleCollapse,
                RectF::new(w - 30.0, btn_y, 24.0, 26.0),
            )];
        }
        let mut x = 86.0;
        let mut items = Vec::with_capacity(4);
        items.push((
            RecordingControlAction::TogglePause,
            RectF::new(x, btn_y, 48.0, 26.0),
        ));
        x += 54.0;
        items.push((
            RecordingControlAction::StopAndSave,
            RectF::new(x, btn_y, 56.0, 26.0),
        ));
        x += 62.0;
        items.push((
            RecordingControlAction::CancelDiscard,
            RectF::new(x, btn_y, 34.0, 26.0),
        ));
        if self.mode.is_fullscreen() {
            x += 40.0;
            items.push((
                RecordingControlAction::ToggleCollapse,
                RectF::new(x, btn_y, 28.0, 26.0),
            ));
        }
        items
    }

    fn hit_test(&self, pt_dip: PointF) -> Option<RecordingControlAction> {
        self.buttons()
            .into_iter()
            .find_map(|(action, rect)| rect.contains(pt_dip).then_some(action))
    }
}

pub(super) struct RecordingControlBar {
    surface: WindowSurface,
    window: Rc<OwnedHwnd>,
    state: Rc<RefCell<BarState>>,
}

impl RecordingControlBar {
    pub(super) fn open(
        mode: RecordingMode,
        monitor_bounds: ScreenRect,
        scale: f32,
        sink: Arc<dyn EventSink>,
    ) -> Result<Self> {
        let state = Rc::new(RefCell::new(BarState {
            mode,
            monitor_bounds,
            scale: scale.max(0.5),
            paused: false,
            collapsed: false,
            elapsed_ms: 0,
            hover: None,
            dirty: true,
        }));
        let frame = state.borrow().frame();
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
                sink,
            },
        )?);
        let hwnd = window
            .as_raw()
            .ok_or_else(windows::core::Error::from_thread)?;
        // SAFETY: Unconditionally excludes the recording control bar from screen capture.
        let _ = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) };

        let gfx = GfxDevice::acquire()?;
        let mut surface = WindowSurface::new(Rc::clone(&window), Arc::clone(&gfx), frame.size())?;
        render_bar(&mut surface, &state.borrow())?;
        state.borrow_mut().dirty = false;
        // SAFETY: Displays the non-activating floating control bar.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        Ok(Self {
            surface,
            window,
            state,
        })
    }

    pub(super) fn update(&mut self, elapsed_ms: u64, paused: bool) {
        let mut st = self.state.borrow_mut();
        if st.elapsed_ms / 1000 != elapsed_ms / 1000 || st.paused != paused || st.dirty {
            st.elapsed_ms = elapsed_ms;
            st.paused = paused;
            st.dirty = false;
            let _ = render_bar(&mut self.surface, &st);
        }
    }

    pub(super) fn toggle_collapse(&mut self) {
        let frame = {
            let mut st = self.state.borrow_mut();
            if !st.mode.is_fullscreen() {
                return;
            }
            st.collapsed = !st.collapsed;
            st.hover = None;
            st.dirty = false;
            st.frame()
        };
        if let Some(hwnd) = self.window.as_raw() {
            // SAFETY: Moves and resizes our owned topmost control bar without activating it.
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    frame.x,
                    frame.y,
                    frame.w as i32,
                    frame.h as i32,
                    SWP_NOACTIVATE,
                )
            };
        }
        let _ = self.surface.resize(frame.size());
        let _ = render_bar(&mut self.surface, &self.state.borrow());
    }
}

struct BarProcedure {
    state: Rc<RefCell<BarState>>,
    sink: Arc<dyn EventSink>,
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
                let next = st.hit_test(pt);
                if st.hover != next {
                    st.hover = next;
                    st.dirty = true;
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let action = {
                    let st = self.state.borrow();
                    let pt = PointF::new(
                        get_x_lparam(lparam) as f32 / st.scale,
                        get_y_lparam(lparam) as f32 / st.scale,
                    );
                    st.hit_test(pt)
                };
                if let Some(action) = action {
                    self.sink.send(AppEvent::RecordingControl(action));
                }
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            _ => None,
        }
    }
}

fn render_bar(surface: &mut WindowSurface, st: &BarState) -> Result<()> {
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
            g: 0.10,
            b: 0.13,
            a: 0.92,
        }),
    );
    painter.stroke_rounded_rect(
        bounds.inset(0.5),
        12.0,
        1.0,
        &Brush::Solid(Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.16,
        }),
    );

    // Status indicator dot (red = recording, amber = paused).
    let dot_color = if st.paused {
        Color::from_rgb8(0xf5, 0x9e, 0x0b)
    } else {
        Color::from_rgb8(0xef, 0x44, 0x44)
    };
    painter.fill_rounded_rect(
        RectF::new(12.0, (h - 10.0) * 0.5, 10.0, 10.0),
        5.0,
        &Brush::Solid(dot_color),
    );

    // Elapsed timer (`00:00`).
    let timer = format_recording_timer(st.elapsed_ms);
    let timer_style = TextStyle {
        size_dip: 13.0,
        weight: 600,
        color: Color::from_rgb8(255, 255, 255),
        align: TextAlign::Left,
        wrap: false,
    };
    painter.draw_text(
        &timer,
        RectF::new(28.0, (h - 18.0) * 0.5, 56.0, 18.0),
        &timer_style,
    );

    // Action buttons.
    for (action, rect) in st.buttons() {
        let hovered = st.hover == Some(action);
        let (bg, fg, label) = match action {
            RecordingControlAction::TogglePause => (
                if hovered {
                    Color {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.18,
                    }
                } else {
                    Color {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.08,
                    }
                },
                Color::from_rgb8(255, 255, 255),
                if st.paused { "▶" } else { "⏸" },
            ),
            RecordingControlAction::StopAndSave => (
                if hovered {
                    Color::from_rgb8(0xdc, 0x26, 0x26)
                } else {
                    Color::from_rgb8(0xef, 0x44, 0x44)
                },
                Color::from_rgb8(255, 255, 255),
                "■",
            ),
            RecordingControlAction::CancelDiscard => (
                if hovered {
                    Color {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.18,
                    }
                } else {
                    Color::TRANSPARENT
                },
                Color {
                    r: 0.85,
                    g: 0.87,
                    b: 0.90,
                    a: 1.0,
                },
                "✕",
            ),
            RecordingControlAction::ToggleCollapse => (
                if hovered {
                    Color {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.18,
                    }
                } else {
                    Color::TRANSPARENT
                },
                Color {
                    r: 0.85,
                    g: 0.87,
                    b: 0.90,
                    a: 1.0,
                },
                if st.collapsed { "▼" } else { "▲" },
            ),
        };
        if bg.a > 0.0 {
            painter.fill_rounded_rect(rect, 7.0, &Brush::Solid(bg));
        }
        let style = TextStyle {
            size_dip: 12.0,
            weight: 600,
            color: fg,
            align: TextAlign::Center,
            wrap: false,
        };
        painter.draw_text(
            label,
            RectF::new(rect.x, rect.y + (rect.h - 16.0) * 0.5, rect.w, 18.0),
            &style,
        );
    }

    painter.finish()?;
    draw.end_draw()?;
    surface.present()
}
