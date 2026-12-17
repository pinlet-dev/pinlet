use pinlet_core::geometry::PhysSize;
use windows::{
    core::{IUnknown, Interface, Result},
    Win32::{
        Foundation::HWND,
        Graphics::{
            DirectComposition::{
                DCompositionCreateDevice3, IDCompositionDevice, IDCompositionRectangleClip,
                IDCompositionTarget, IDCompositionVisual, IDCompositionVisual3,
            },
            Dxgi::{
                Common::{
                    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
                },
                IDXGIOutput, IDXGISwapChain1, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
                DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
            },
        },
    },
};

use super::device::GfxDevice;

/// Owns the visual tree attached to a single composition window.
pub(super) struct Composition {
    visual: IDCompositionVisual3,
    clip: Option<RoundedClip>,
    target: IDCompositionTarget,
    device: IDCompositionDevice,
}

struct RoundedClip {
    rect: IDCompositionRectangleClip,
    size: PhysSize,
    radius: f32,
}

impl Composition {
    #[cfg(feature = "web")]
    pub(super) fn layers(
        &self,
    ) -> (
        &IDCompositionDevice,
        &IDCompositionTarget,
        &IDCompositionVisual3,
    ) {
        (&self.device, &self.target, &self.visual)
    }

    pub(super) fn new(gfx: &GfxDevice, hwnd: HWND, chain: &IDXGISwapChain1) -> Result<Self> {
        // SAFETY: The caller validates its live HWND. The DXGI device and swap chain
        // belong to the same D3D11 device and remain live throughout.
        unsafe {
            let device: IDCompositionDevice = DCompositionCreateDevice3(gfx.dxgi_device())?;
            let target = device.CreateTargetForHwnd(hwnd, true)?;
            let visual: IDCompositionVisual3 = device.CreateVisual()?.cast()?;
            visual.SetContent(chain)?;
            target.SetRoot(&visual)?;
            device.Commit()?;
            Ok(Self {
                visual,
                clip: None,
                target,
                device,
            })
        }
    }

    pub(super) fn set_opacity(&self, opacity: f32) -> Result<()> {
        // SAFETY: Both interfaces belong to this live visual tree on its owning UI thread.
        // The surface validates the opacity before passing it to this float overload.
        unsafe {
            self.visual.SetOpacity2(opacity)?;
            self.device.Commit()
        }
    }

    pub(super) fn set_rounded_clip(&mut self, size: PhysSize, radius_px: f32) -> Result<()> {
        let radius = radius_px.min(size.w.min(size.h) as f32 / 2.0);
        if self
            .clip
            .as_ref()
            .is_some_and(|clip| clip.size == size && clip.radius == radius)
        {
            return Ok(());
        }

        // SAFETY: These interfaces belong to the same live visual tree. The clip
        // covers the physical swap chain and each nonnegative radius fits inside it.
        let rect = unsafe {
            let rect = match &self.clip {
                Some(clip) => clip.rect.clone(),
                None => self.device.CreateRectangleClip()?,
            };
            rect.SetLeft2(0.0)?;
            rect.SetTop2(0.0)?;
            rect.SetRight2(size.w as f32)?;
            rect.SetBottom2(size.h as f32)?;
            rect.SetTopLeftRadiusX2(radius)?;
            rect.SetTopLeftRadiusY2(radius)?;
            rect.SetTopRightRadiusX2(radius)?;
            rect.SetTopRightRadiusY2(radius)?;
            rect.SetBottomLeftRadiusX2(radius)?;
            rect.SetBottomLeftRadiusY2(radius)?;
            rect.SetBottomRightRadiusX2(radius)?;
            rect.SetBottomRightRadiusY2(radius)?;
            if self.clip.is_none() {
                self.visual.SetClip(&rect)?;
            }
            self.device.Commit()?;
            rect
        };
        self.clip = Some(RoundedClip { rect, size, radius });
        Ok(())
    }
}

impl Drop for Composition {
    fn drop(&mut self) {
        // SAFETY: These COM objects belong to this visual tree and remain live through
        // the commit. It is harmless if the window has already been destroyed.
        unsafe {
            let _ = self.visual.SetContent(None::<&IUnknown>);
            let _ = self.target.SetRoot(None::<&IDCompositionVisual>);
            let _ = self.device.Commit();
        }
    }
}

pub(super) fn create_swap_chain(gfx: &GfxDevice, size: PhysSize) -> Result<IDXGISwapChain1> {
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: size.w,
        Height: size.h,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
        ..Default::default()
    };
    gfx.with_resource_lock(|| {
        // SAFETY: The initialized descriptor and D3D11 device remain live throughout
        // the call. Both belong to the same DXGI factory's adapter.
        unsafe {
            gfx.dxgi_factory().CreateSwapChainForComposition(
                gfx.d3d_device(),
                &desc,
                None::<&IDXGIOutput>,
            )
        }
    })
}
