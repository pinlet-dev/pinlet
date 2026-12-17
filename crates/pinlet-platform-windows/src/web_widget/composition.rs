use std::{rc::Rc, sync::Arc};

use pinlet_core::{
    geometry::{PhysPoint, PhysSize, ScreenRect},
    widget::Opacity,
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2CompositionController;
use windows::{
    core::{Interface, Result},
    Win32::Graphics::DirectComposition::{
        IDCompositionRectangleClip, IDCompositionScaleTransform, IDCompositionVisual,
        IDCompositionVisual3,
    },
};

use crate::{
    gfx::{GfxDevice, WindowSurface},
    win_util::raii::OwnedHwnd,
};

pub(super) struct WebComposition {
    web: IDCompositionVisual,
    root: IDCompositionVisual3,
    scale: IDCompositionScaleTransform,
    clip: IDCompositionRectangleClip,
    pub chrome: WindowSurface,
}

impl WebComposition {
    pub fn new(window: Rc<OwnedHwnd>, gfx: Arc<GfxDevice>, size: PhysSize) -> Result<Self> {
        let chrome = WindowSurface::new(window, gfx, size)?;
        let (device, target, chrome_visual) = chrome.composition_layers();
        // SAFETY: The target and all new visuals belong to the same STA device.
        let (root, web, scale, clip) = unsafe {
            let root: IDCompositionVisual3 = device.CreateVisual()?.cast()?;
            let clipped = device.CreateVisual()?;
            let scaled = device.CreateVisual()?;
            let web = device.CreateVisual()?;
            let scale = device.CreateScaleTransform()?;
            let clip = device.CreateRectangleClip()?;
            scaled.SetTransform(&scale)?;
            scaled.AddVisual(&web, true, None::<&IDCompositionVisual>)?;
            clipped.SetClip(&clip)?;
            clipped.AddVisual(&scaled, true, None::<&IDCompositionVisual>)?;
            // The previous root becomes the chrome sibling above the clipped page.
            target.SetRoot(&root)?;
            root.AddVisual(&clipped, true, None::<&IDCompositionVisual>)?;
            root.AddVisual(chrome_visual, true, &clipped)?;
            (root, web, scale, clip)
        };
        Ok(Self {
            root,
            web,
            scale,
            clip,
            chrome,
        })
    }

    pub fn attach(&self, controller: &ICoreWebView2CompositionController) -> Result<()> {
        // SAFETY: The visual and composition controller are live on this STA.
        unsafe { controller.SetRootVisualTarget(&self.web) }
    }

    pub fn opacity(&self, opacity: Opacity) -> Result<()> {
        // SAFETY: The opacity type keeps values within the DComp API's range.
        unsafe { self.root.SetOpacity2(opacity.get()) }?;
        self.commit()
    }

    pub fn offset(&self, offset: PhysPoint) -> Result<()> {
        // SAFETY: All offsets are finite signed physical pixels for this visual.
        unsafe {
            self.web.SetOffsetX2(offset.x as f32)?;
            self.web.SetOffsetY2(offset.y as f32)
        }
    }

    pub fn scale(&self, scale: f32) -> Result<()> {
        // SAFETY: The initialized transform is used on the owning STA.
        unsafe {
            self.scale.SetScaleX2(scale)?;
            self.scale.SetScaleY2(scale)
        }
    }

    pub fn clip(&self, size: PhysSize, radius: f32) -> Result<()> {
        self.clip_area(ScreenRect::new(0, 0, size.w, size.h), radius)
    }

    pub fn clip_area(&self, rect: ScreenRect, radius: f32) -> Result<()> {
        let radius = radius.min(rect.w.min(rect.h) as f32 * 0.5);
        // SAFETY: The clip sizes and radii are nonnegative and finite.
        unsafe {
            self.clip.SetLeft2(rect.x as f32)?;
            self.clip.SetTop2(rect.y as f32)?;
            self.clip.SetRight2(rect.right() as f32)?;
            self.clip.SetBottom2(rect.bottom() as f32)?;
            self.clip.SetTopLeftRadiusX2(radius)?;
            self.clip.SetTopLeftRadiusY2(radius)?;
            self.clip.SetTopRightRadiusX2(radius)?;
            self.clip.SetTopRightRadiusY2(radius)?;
            self.clip.SetBottomLeftRadiusX2(radius)?;
            self.clip.SetBottomLeftRadiusY2(radius)?;
            self.clip.SetBottomRightRadiusX2(radius)?;
            self.clip.SetBottomRightRadiusY2(radius)
        }
    }

    pub fn clip_area_bottom_rounded(&self, rect: ScreenRect, bottom_radius: f32) -> Result<()> {
        let radius = bottom_radius.min(rect.w.min(rect.h) as f32 * 0.5);
        // SAFETY: The clip sizes and bottom radii are nonnegative and finite.
        unsafe {
            self.clip.SetLeft2(rect.x as f32)?;
            self.clip.SetTop2(rect.y as f32)?;
            self.clip.SetRight2(rect.right() as f32)?;
            self.clip.SetBottom2(rect.bottom() as f32)?;
            self.clip.SetTopLeftRadiusX2(0.0)?;
            self.clip.SetTopLeftRadiusY2(0.0)?;
            self.clip.SetTopRightRadiusX2(0.0)?;
            self.clip.SetTopRightRadiusY2(0.0)?;
            self.clip.SetBottomLeftRadiusX2(radius)?;
            self.clip.SetBottomLeftRadiusY2(radius)?;
            self.clip.SetBottomRightRadiusX2(radius)?;
            self.clip.SetBottomRightRadiusY2(radius)
        }
    }

    pub fn commit(&self) -> Result<()> {
        // SAFETY: The context owns this live DComp device on the current thread.
        unsafe { self.chrome.composition_layers().0.Commit() }
    }
}
