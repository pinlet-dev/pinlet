use std::{rc::Rc, sync::Arc};

use pinlet_core::geometry::PhysSize;
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::{ERROR_INVALID_WINDOW_HANDLE, E_INVALIDARG, E_UNEXPECTED, HWND},
        Graphics::{
            Direct2D::{
                Common::{
                    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
                },
                ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Image, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
                D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN},
                IDXGISurface, IDXGISwapChain1, DXGI_PRESENT, DXGI_SWAP_CHAIN_FLAG,
            },
        },
        UI::WindowsAndMessaging::{
            GetWindowLongW, GWL_EXSTYLE, WINDOW_EX_STYLE, WS_EX_NOREDIRECTIONBITMAP,
        },
    },
};

use crate::{runtime::dpi::window_dpi, win_util::raii::OwnedHwnd};

use super::{
    composition::{create_swap_chain, Composition},
    d2d_painter::D2dPainter,
    device::GfxDevice,
    text::TextCache,
    texture::FrameTexture,
};

#[derive(PartialEq, Eq)]
enum FrameState {
    Idle,
    Drawing,
    Ready,
}

/// A premultiplied DirectComposition surface owned by the window's UI thread.
pub struct WindowSurface {
    // Release drawing resources before the swap chain and visual tree, and all
    // native resources before the shared GPU device.
    context: ID2D1DeviceContext,
    text: TextCache,
    swap_chain: IDXGISwapChain1,
    composition: Composition,
    window: Rc<OwnedHwnd>,
    gfx: Arc<GfxDevice>,
    size: PhysSize,
    frame: FrameState,
    target_bound: bool,
}

impl WindowSurface {
    /// Attaches to a window created with `WS_EX_NOREDIRECTIONBITMAP`.
    /// The initial size is the desired client area in physical pixels.
    pub fn new(window: Rc<OwnedHwnd>, gfx: Arc<GfxDevice>, size: PhysSize) -> Result<Self> {
        require_size(size)?;
        let hwnd = live_window(&window)?;
        // SAFETY: The window is live and owned by the current thread. GWL_EXSTYLE
        // requests the extended-style value, which is a 32-bit mask.
        let style = WINDOW_EX_STYLE(unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32);
        if !style.contains(WS_EX_NOREDIRECTIONBITMAP) {
            return Err(Error::new(
                E_INVALIDARG,
                "A composition surface requires WS_EX_NOREDIRECTIONBITMAP",
            ));
        }

        let swap_chain = create_swap_chain(&gfx, size)?;
        // SAFETY: The shared D2D device is valid and initializes a new UI-thread context.
        let context = unsafe {
            gfx.d2d_device()
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
        }?;
        let text = TextCache::new(gfx.dwrite_factory())?;
        set_target(&gfx, &context, &swap_chain)?;
        let composition = Composition::new(&gfx, hwnd, &swap_chain)?;
        Ok(Self {
            context,
            text,
            swap_chain,
            composition,
            gfx,
            window,
            size,
            frame: FrameState::Idle,
            target_bound: true,
        })
    }

    pub fn size(&self) -> PhysSize {
        self.size
    }

    #[cfg(feature = "web")]
    pub(crate) fn composition_layers(
        &self,
    ) -> (
        &windows::Win32::Graphics::DirectComposition::IDCompositionDevice,
        &windows::Win32::Graphics::DirectComposition::IDCompositionTarget,
        &windows::Win32::Graphics::DirectComposition::IDCompositionVisual3,
    ) {
        self.composition.layers()
    }

    pub(crate) fn hwnd(&self) -> Option<HWND> {
        self.window.as_raw()
    }

    /// Wraps a desktop texture from this graphics device as an opaque D2D source.
    pub(crate) fn desktop_bitmap(&self, texture: &FrameTexture) -> Result<ID2D1Bitmap1> {
        let properties = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        self.gfx.with_resource_lock(|| {
            let source = texture.dxgi_surface()?;
            // SAFETY: The context and texture are live. Direct2D validates that the
            // surface is compatible with this context and retains its own reference.
            unsafe {
                self.context
                    .CreateBitmapFromDxgiSurface(&source, Some(&properties))
            }
        })
    }

    /// Sets the composition visual's opacity in `[0.0, 1.0]` without drawing a new frame.
    pub fn set_opacity(&self, opacity: f32) -> Result<()> {
        if !(0.0..=1.0).contains(&opacity) {
            return Err(Error::new(
                E_INVALIDARG,
                "Surface opacity must be in [0, 1]",
            ));
        }
        live_window(&self.window)?;
        self.composition.set_opacity(opacity)
    }

    pub(crate) fn set_rounded_clip(&mut self, radius_px: f32) -> Result<()> {
        self.composition.set_rounded_clip(self.size, radius_px)
    }

    /// Changes the back buffers to a nonzero physical client size.
    pub fn resize(&mut self, size: PhysSize) -> Result<()> {
        if self.frame == FrameState::Drawing {
            return Err(Error::new(E_UNEXPECTED, "Cannot resize during BeginDraw"));
        }
        require_size(size)?;
        live_window(&self.window)?;
        if self.size == size {
            return self.bind_target();
        }

        self.release_target();
        let resized = self.gfx.with_resource_lock(|| {
            // SAFETY: The D2D context no longer holds its back-buffer target, and
            // no production caller receives a reference to the back buffers.
            unsafe {
                self.swap_chain.ResizeBuffers(
                    0,
                    size.w,
                    size.h,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )
            }
        });
        if resized.is_ok() {
            self.size = size;
            self.frame = FrameState::Idle;
        }

        // A failed ResizeBuffers leaves the old buffers in place. Reattach them
        // so a caller can continue using the old surface after receiving the error.
        let rebound = self.bind_target();
        if rebound.is_err() {
            self.frame = FrameState::Idle;
        }
        resized.and(rebound)
    }

    /// Starts a frame with DIP scaling for the window's current monitor DPI.
    pub fn begin_draw(&mut self) -> Result<DrawSession<'_>> {
        if self.frame != FrameState::Idle {
            return Err(Error::new(
                E_UNEXPECTED,
                "End and present the current frame first",
            ));
        }
        let hwnd = live_window(&self.window)?;
        let dpi = window_dpi(hwnd)
            .ok_or_else(|| Error::new(E_UNEXPECTED, "Could not read window DPI"))?;
        self.bind_target()?;
        // SAFETY: This UI thread exclusively uses the context, which has a bound
        // target and no active draw. The window DPI is finite and positive.
        unsafe {
            self.context.SetDpi(dpi as f32, dpi as f32);
            self.context.BeginDraw();
        }
        self.frame = FrameState::Drawing;
        Ok(DrawSession {
            surface: self,
            dpi,
            active: true,
        })
    }

    /// Queues the completed frame for presentation at the next vertical interval.
    pub fn present(&mut self) -> Result<()> {
        if self.frame != FrameState::Ready {
            return Err(Error::new(
                E_UNEXPECTED,
                "Present requires a successful EndDraw",
            ));
        }
        live_window(&self.window)?;
        self.frame = FrameState::Idle;
        self.gfx.with_resource_lock(|| {
            // SAFETY: EndDraw has finished using the live swap chain's target.
            unsafe { self.swap_chain.Present(1, DXGI_PRESENT(0)) }.ok()
        })
    }

    fn finish_draw(&mut self, ready: bool) -> Result<()> {
        // SAFETY: The draw session pairs this call with exactly one BeginDraw
        // on the same live UI-thread context. No output tags are needed.
        let result = unsafe { self.context.EndDraw(None, None) };
        self.frame = if ready && result.is_ok() {
            FrameState::Ready
        } else {
            FrameState::Idle
        };
        if result.is_err() {
            self.release_target();
        }
        result
    }

    fn bind_target(&mut self) -> Result<()> {
        if !self.target_bound {
            set_target(&self.gfx, &self.context, &self.swap_chain)?;
            self.target_bound = true;
        }
        Ok(())
    }

    fn release_target(&mut self) {
        if self.target_bound {
            // SAFETY: No draw session is active when releasing the context's target.
            unsafe { self.context.SetTarget(None::<&ID2D1Image>) };
            self.target_bound = false;
        }
    }

    #[cfg(test)]
    pub(super) fn swap_chain(&self) -> &IDXGISwapChain1 {
        &self.swap_chain
    }
}

impl Drop for WindowSurface {
    fn drop(&mut self) {
        if self.frame == FrameState::Drawing {
            let _ = self.finish_draw(false);
        }
        self.release_target();
    }
}

/// A drawing scope that restores the context even when the caller returns early.
pub struct DrawSession<'draw> {
    surface: &'draw mut WindowSurface,
    dpi: u32,
    active: bool,
}

impl DrawSession<'_> {
    pub fn dpi(&self) -> u32 {
        self.dpi
    }

    /// Borrows this frame's drawing context and text cache.
    /// Call the painter's `finish` to check for drawing errors before ending the frame.
    pub fn painter(&mut self) -> D2dPainter<'_> {
        D2dPainter::new(
            &self.surface.context,
            &mut self.surface.text,
            self.dpi as f32,
        )
    }

    pub fn end_draw(mut self) -> Result<()> {
        self.active = false;
        self.surface.finish_draw(true)
    }
}

impl Drop for DrawSession<'_> {
    fn drop(&mut self) {
        if self.active {
            let _ = self.surface.finish_draw(false);
        }
    }
}

fn live_window(window: &OwnedHwnd) -> Result<HWND> {
    window
        .as_raw()
        .ok_or_else(|| Error::from_hresult(ERROR_INVALID_WINDOW_HANDLE.to_hresult()))
}

fn require_size(size: PhysSize) -> Result<()> {
    if size.is_empty() {
        return Err(Error::new(
            E_INVALIDARG,
            "A composition surface needs a nonzero size",
        ));
    }
    Ok(())
}

fn set_target(
    gfx: &GfxDevice,
    context: &ID2D1DeviceContext,
    chain: &IDXGISwapChain1,
) -> Result<()> {
    let properties = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
        ..Default::default()
    };
    gfx.with_resource_lock(|| {
        // SAFETY: The flip chain and D2D context were created from the same device.
        // Buffer zero is live, and the properties describe an initialized target bitmap.
        unsafe {
            let back_buffer: IDXGISurface = chain.GetBuffer(0)?;
            let bitmap = context.CreateBitmapFromDxgiSurface(&back_buffer, Some(&properties))?;
            context.SetTarget(&bitmap);
            Ok(())
        }
    })
}
