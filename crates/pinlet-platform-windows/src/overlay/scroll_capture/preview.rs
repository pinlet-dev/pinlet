//! Compact side real-time long-image preview window (`WDA_EXCLUDEFROMCAPTURE`).

use std::{rc::Rc, sync::Arc};

use pinlet_core::{
    geometry::{MonitorInfo, PhysSize, ScreenRect},
    image::CpuImage,
    scroll_capture::{place_preview_window, CHROME_GAP_DIP},
};
use pinlet_ui::{Brush, Color, Painter, RectF, TextAlign, TextStyle};
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Direct2D::ID2D1Bitmap1,
        UI::WindowsAndMessaging::{
            SetWindowDisplayAffinity, ShowWindow, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE,
            WM_ERASEBKGND, WNDCLASS_STYLES, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

use crate::{
    gfx::{FrameTexture, GfxDevice, WindowSurface},
    system::locale,
    win_util::{
        raii::OwnedHwnd,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
    },
};

use super::worker::PreviewUpdate;

const PREVIEW_W_DIP: f32 = 220.0;
const PREVIEW_MIN_H_DIP: f32 = 240.0;
const PREVIEW_MAX_H_DIP: f32 = 560.0;
const HEADER_H_DIP: f32 = 30.0;
const BANNER_H_DIP: f32 = 42.0;
const CANVAS_PAD_DIP: f32 = 10.0;

static PREVIEW_CLASS: WindowClass = WindowClass::new("Pinlet.ScrollPreview", WNDCLASS_STYLES(0));

struct PreviewModel {
    width: u32,
    total_height: u32,
    frame_count: u32,
    lost_overlap: bool,
    max_height_reached: bool,
    thumb_size: PhysSize,
}

pub(super) struct ScrollPreviewWindow {
    // Drop D2D bitmap and texture before surface and native window.
    bitmap: Option<ID2D1Bitmap1>,
    texture: Option<FrameTexture>,
    surface: WindowSurface,
    gfx: Arc<GfxDevice>,
    model: PreviewModel,
    accent: Color,
    scale: f32,
    dip_size: (f32, f32),
    _window: Rc<OwnedHwnd>,
}

impl ScrollPreviewWindow {
    pub(super) fn open(
        selection: ScreenRect,
        monitor: &MonitorInfo,
        accent: Color,
        gfx: &Arc<GfxDevice>,
    ) -> Result<Self> {
        let scale = monitor.scale.max(0.5);
        let work_h_dip = (monitor.work_area.h as f32 / scale - 24.0).max(PREVIEW_MIN_H_DIP);
        let sel_h_dip = selection.h as f32 / scale;
        let h_dip = sel_h_dip
            .clamp(PREVIEW_MIN_H_DIP, PREVIEW_MAX_H_DIP)
            .min(work_h_dip);
        let w_dip = PREVIEW_W_DIP.min((monitor.work_area.w as f32 / scale - 16.0).max(120.0));
        let phys_size = PhysSize::new(
            (w_dip * scale).round().max(64.0) as u32,
            (h_dip * scale).round().max(120.0) as u32,
        );
        let gap_px = (CHROME_GAP_DIP * scale).round() as i32;
        let (frame, _side) = place_preview_window(selection, phys_size, monitor.work_area, gap_px);

        let window = Rc::new(PREVIEW_CLASS.create(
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
            PreviewProcedure,
        )?);
        let hwnd = window
            .as_raw()
            .ok_or_else(windows::core::Error::from_thread)?;
        // SAFETY: Unconditionally excludes the side preview window from screen capture.
        let _ = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) };

        let surface = WindowSurface::new(Rc::clone(&window), Arc::clone(gfx), frame.size())?;
        let mut preview = Self {
            bitmap: None,
            texture: None,
            surface,
            gfx: Arc::clone(gfx),
            model: PreviewModel {
                width: selection.w,
                total_height: selection.h,
                frame_count: 0,
                lost_overlap: false,
                max_height_reached: false,
                thumb_size: PhysSize::default(),
            },
            accent,
            scale,
            dip_size: (w_dip, h_dip),
            _window: window,
        };
        preview.redraw()?;
        // SAFETY: Shows the non-activating preview popup after its first frame is presented.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        Ok(preview)
    }

    /// Recommended maximum physical dimensions for downscaled preview thumbnails.
    pub(super) fn thumbnail_budget(&self) -> (u32, u32) {
        let max_w = ((self.dip_size.0 - CANVAS_PAD_DIP * 2.0).max(40.0) * self.scale).ceil() as u32;
        let max_h = ((self.dip_size.1 - HEADER_H_DIP - CANVAS_PAD_DIP * 2.0).max(60.0) * self.scale)
            .ceil() as u32;
        (max_w.max(64), max_h.max(96))
    }

    pub(super) fn apply_update(&mut self, update: PreviewUpdate) {
        self.model.width = update.width;
        self.model.total_height = update.total_height;
        self.model.frame_count = update.frame_count;
        self.model.lost_overlap = update.lost_overlap;
        self.model.max_height_reached = update.max_height_reached;
        if let Some(thumb) = update.thumbnail {
            let _ = self.upload_thumbnail(&thumb);
        }
        let _ = self.redraw();
    }

    fn upload_thumbnail(&mut self, thumb: &CpuImage) -> Result<()> {
        if thumb.size.is_empty() {
            return Ok(());
        }
        let same_size = self
            .texture
            .as_ref()
            .is_some_and(|tex| tex.size() == thumb.size);
        if same_size {
            if let Some(tex) = self.texture.as_ref() {
                tex.upload(thumb)?;
                self.model.thumb_size = thumb.size;
                return Ok(());
            }
        }
        self.bitmap = None;
        self.texture = None;
        let texture = FrameTexture::from_image(Arc::clone(&self.gfx), thumb)?;
        let bitmap = self.surface.desktop_bitmap(&texture)?;
        self.texture = Some(texture);
        self.bitmap = Some(bitmap);
        self.model.thumb_size = thumb.size;
        Ok(())
    }

    fn redraw(&mut self) -> Result<()> {
        let (w, h) = self.dip_size;
        let bounds = RectF::new(0.0, 0.0, w, h);
        let mut draw = self.surface.begin_draw()?;
        let mut painter = draw.painter();
        painter.clear(Color::TRANSPARENT);

        // Card background + border.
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
        let border_color = if self.model.lost_overlap {
            Color {
                r: 0.96,
                g: 0.62,
                b: 0.04,
                a: 0.85,
            }
        } else {
            Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.18,
            }
        };
        painter.stroke_rounded_rect(bounds.inset(0.5), 11.0, 1.0, &Brush::Solid(border_color));

        // Top header bar: status indicator + cumulative dimensions.
        let dot_color = if self.model.lost_overlap {
            Color::from_rgb8(0xf5, 0x9e, 0x0b)
        } else if self.model.max_height_reached {
            Color::from_rgb8(0x22, 0xc5, 0x5e)
        } else {
            self.accent
        };
        painter.fill_rounded_rect(
            RectF::new(11.0, (HEADER_H_DIP - 8.0) * 0.5, 8.0, 8.0),
            4.0,
            &Brush::Solid(dot_color),
        );
        let dims = format!("{} × {} px", self.model.width, self.model.total_height);
        let header_style = TextStyle {
            size_dip: 12.0,
            weight: 600,
            color: Color::from_rgb8(255, 255, 255),
            align: TextAlign::Left,
            wrap: false,
        };
        painter.draw_text(
            &dims,
            RectF::new(25.0, 7.0, (w - 35.0).max(0.0), 18.0),
            &header_style,
        );

        let mut content_top = HEADER_H_DIP + 2.0;
        let s = locale::strings();

        // Warning / status banner at top of preview when overlap is lost, capped, or starting.
        if self.model.lost_overlap {
            draw_banner(
                &mut painter,
                RectF::new(8.0, content_top, (w - 16.0).max(0.0), BANNER_H_DIP),
                Color {
                    r: 0.85,
                    g: 0.42,
                    b: 0.04,
                    a: 0.92,
                },
                s.scroll_lost_overlap,
            );
            content_top += BANNER_H_DIP + 6.0;
        } else if self.model.max_height_reached {
            draw_banner(
                &mut painter,
                RectF::new(8.0, content_top, (w - 16.0).max(0.0), 26.0),
                Color {
                    r: 0.10,
                    g: 0.55,
                    b: 0.32,
                    a: 0.90,
                },
                s.scroll_max_height,
            );
            content_top += 32.0;
        } else if self.model.frame_count <= 1 {
            draw_banner(
                &mut painter,
                RectF::new(8.0, content_top, (w - 16.0).max(0.0), 24.0),
                Color {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.09,
                },
                s.scroll_hint,
            );
            content_top += 30.0;
        }

        // Proportional long-image overview canvas.
        let canvas = RectF::new(
            CANVAS_PAD_DIP,
            content_top,
            (w - CANVAS_PAD_DIP * 2.0).max(1.0),
            (h - content_top - CANVAS_PAD_DIP).max(1.0),
        );
        painter.fill_rounded_rect(
            canvas,
            6.0,
            &Brush::Solid(Color {
                r: 0.04,
                g: 0.05,
                b: 0.07,
                a: 0.85,
            }),
        );
        if let Some(bitmap) = self.bitmap.as_ref() {
            let tw = self.model.thumb_size.w.max(1) as f32;
            let th = self.model.thumb_size.h.max(1) as f32;
            let inner = canvas.inset(4.0);
            let fit = (inner.w / tw).min(inner.h / th);
            let dw = (tw * fit).max(1.0);
            let dh = (th * fit).max(1.0);
            let dst = RectF::new(
                inner.x + (inner.w - dw) * 0.5,
                inner.y + (inner.h - dh) * 0.5,
                dw,
                dh,
            );
            painter.draw_bitmap(bitmap, dst);
            painter.stroke_rounded_rect(
                dst,
                2.0,
                1.0,
                &Brush::Solid(Color {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.22,
                }),
            );
        }

        painter.finish()?;
        draw.end_draw()?;
        self.surface.present()
    }
}

fn draw_banner(painter: &mut dyn Painter, rect: RectF, bg: Color, text: &str) {
    painter.fill_rounded_rect(rect, 6.0, &Brush::Solid(bg));
    let style = TextStyle {
        size_dip: 11.0,
        weight: 600,
        color: Color::from_rgb8(255, 255, 255),
        align: TextAlign::Center,
        wrap: true,
    };
    painter.draw_text(
        text,
        RectF::new(
            rect.x + 6.0,
            rect.y + 4.0,
            (rect.w - 12.0).max(0.0),
            (rect.h - 6.0).max(0.0),
        ),
        &style,
    );
}

struct PreviewProcedure;

impl WindowProcedure for PreviewProcedure {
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
