use std::{rc::Rc, sync::Arc};

use pinlet_core::{geometry::PhysSize, image::CpuImage};
use windows::{
    core::Result,
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::IsWindowVisible},
};

use crate::gfx::{FrameTexture, GfxDevice};

use super::{client_size, live_hwnd, WidgetRenderer, WidgetView, WidgetWindow};

impl WidgetWindow {
    pub(in crate::overlay) fn set_live(&self) {
        self.view.borrow_mut().live = true;
    }

    pub(in crate::overlay) fn present_live_frame(&self, texture: Arc<FrameTexture>) -> Result<()> {
        let mut view = self.view.borrow_mut();
        if !view.live {
            return Ok(());
        }
        let hwnd = live_hwnd(&self.window)?;
        self.ensure_renderer(&mut view, hwnd, texture.device())?;
        let source_aspect = texture.size().aspect().unwrap_or(1.0);
        if let Some(renderer) = &mut view.renderer {
            renderer.bind_texture(texture)?;
        }
        view.source_aspect = source_aspect;
        // SAFETY: This is our live HWND on the UI thread.
        if unsafe { IsWindowVisible(hwnd) }.as_bool() {
            view.redraw()?;
        }
        Ok(())
    }

    pub(in crate::overlay) fn rebuild_graphics(&self, gfx: &Arc<GfxDevice>) -> Result<()> {
        let hwnd = live_hwnd(&self.window)?;
        let mut view = self.view.borrow_mut();
        self.ensure_renderer(&mut view, hwnd, gfx)?;
        view.redraw()
    }

    pub(in crate::overlay) fn restore_cached_frame(&self, image: &CpuImage) -> Result<()> {
        let mut view = self.view.borrow_mut();
        let hwnd = live_hwnd(&self.window)?;
        let gfx = GfxDevice::acquire()?;
        self.ensure_renderer(&mut view, hwnd, &gfx)?;
        if let Some(renderer) = view
            .renderer
            .as_mut()
            .filter(|renderer| !renderer.has_image())
        {
            renderer.upload_image(image)?;
            view.source_aspect = image.size.aspect().unwrap_or(1.0);
            view.redraw()?;
        }
        Ok(())
    }

    fn ensure_renderer(
        &self,
        view: &mut WidgetView,
        hwnd: HWND,
        gfx: &Arc<GfxDevice>,
    ) -> Result<()> {
        if !view
            .renderer
            .as_ref()
            .is_some_and(|renderer| renderer.uses_device(gfx))
        {
            let size = client_size(hwnd)?;
            // DirectComposition permits only one topmost target for this HWND.
            drop(view.renderer.take());
            view.renderer = Some(self.new_renderer(view, Arc::clone(gfx), size)?);
        }
        Ok(())
    }

    pub(super) fn new_renderer(
        &self,
        view: &WidgetView,
        gfx: Arc<GfxDevice>,
        size: PhysSize,
    ) -> Result<WidgetRenderer> {
        let renderer = WidgetRenderer::new(
            Rc::clone(&self.window),
            size,
            gfx,
            view.use_composition_clip,
        )?;
        renderer.set_opacity(view.opacity.get())?;
        Ok(renderer)
    }
}
