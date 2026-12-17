use std::{
    slice,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use pinlet_core::{
    geometry::{PhysSize, ScreenRect},
    image::CpuImage,
};
use windows::{
    core::{Error, Interface, Result},
    Win32::{
        Foundation::{ERROR_NOT_READY, E_INVALIDARG, E_OUTOFMEMORY, E_UNEXPECTED},
        Graphics::{
            Direct3D11::{
                ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BIND_SHADER_RESOURCE,
                D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
                D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
                D3D11_USAGE_STAGING,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                IDXGISurface,
            },
        },
    },
};

use super::device::GfxDevice;

const BYTES_PER_PIXEL: u32 = 4;

/// Crop-sized, single-mip GPU storage for straight-alpha BGRA8 frames.
pub struct FrameTexture {
    texture: ID3D11Texture2D,
    device: Arc<GfxDevice>,
    size: PhysSize,
    initialized: AtomicBool,
}

impl FrameTexture {
    /// Allocates a texture at the requested physical pixel size.
    /// Upload pixels before reading it back.
    pub fn new(device: Arc<GfxDevice>, size: PhysSize) -> Result<Self> {
        Self::create(device, size, None)
    }

    /// Initializes the texture from a top-down, straight-alpha BGRA image.
    pub fn from_image(device: Arc<GfxDevice>, image: &CpuImage) -> Result<Self> {
        Self::create(device, image.size, Some(image))
    }

    pub fn size(&self) -> PhysSize {
        self.size
    }

    pub(crate) fn device(&self) -> &Arc<GfxDevice> {
        &self.device
    }

    /// Replaces the pixels of an existing texture of identical dimensions.
    pub fn upload(&self, image: &CpuImage) -> Result<()> {
        let pitch = upload_pitch(self.size, image)?;
        self.device.with_immediate_context(|context| {
            // SAFETY: The device owns the texture. Its one subresource has the image's
            // dimensions, and the checked row pitch covers every source row until the call returns.
            unsafe {
                context.UpdateSubresource(
                    &self.texture,
                    0,
                    None,
                    image.data.as_ptr().cast(),
                    pitch,
                    0,
                );
                self.device.d3d_device().GetDeviceRemovedReason()?;
            }
            self.initialized.store(true, Ordering::Release);
            Ok(())
        })
    }

    /// Copies a region of an acquired capture surface onto this GPU texture.
    ///
    /// # Safety
    ///
    /// The source must be the still-acquired BGRA8 surface on this texture's
    /// D3D11 device. Its actual pixel size must equal `buffer_size`.
    pub(crate) unsafe fn copy_capture_region(
        &self,
        source: &ID3D11Texture2D,
        buffer_size: PhysSize,
        region: ScreenRect,
    ) -> Result<()> {
        if region.size() != self.size {
            return Err(Error::new(E_INVALIDARG, "The crop and frame sizes differ"));
        }
        let crop = crop_box(buffer_size, region)?;
        self.device.with_immediate_context(|context| {
            // SAFETY: The caller holds the initialized capture frame on the same device.
            // The checked crop fits the source and covers the entire destination.
            unsafe {
                context.CopySubresourceRegion(&self.texture, 0, 0, 0, 0, source, 0, Some(&crop));
                self.device.d3d_device().GetDeviceRemovedReason()?;
            }
            self.initialized.store(true, Ordering::Release);
            Ok(())
        })
    }

    /// Copies the pixels synchronously through a CPU-readable staging resource.
    pub fn readback(&self) -> Result<CpuImage> {
        self.readback_region(None)
    }

    pub(crate) fn readback_region(&self, region: Option<ScreenRect>) -> Result<CpuImage> {
        if !self.initialized.load(Ordering::Acquire) {
            return Err(Error::new(
                ERROR_NOT_READY.to_hresult(),
                "Upload pixels before reading the texture",
            ));
        }
        // SAFETY: A completed creation or upload initializes every pixel. The private
        // texture is never mapped, and the context lock serializes all frame operations.
        unsafe { read_bgra_texture(&self.device, &self.texture, region) }
    }

    pub(crate) fn dxgi_surface(&self) -> Result<IDXGISurface> {
        self.texture.cast()
    }

    fn create(device: Arc<GfxDevice>, size: PhysSize, image: Option<&CpuImage>) -> Result<Self> {
        let mut desc = bgra_desc(size)?;
        desc.Usage = D3D11_USAGE_DEFAULT;
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
        let initial = image
            .map(|image| {
                Ok::<_, Error>(D3D11_SUBRESOURCE_DATA {
                    pSysMem: image.data.as_ptr().cast(),
                    SysMemPitch: upload_pitch(size, image)?,
                    SysMemSlicePitch: 0,
                })
            })
            .transpose()?;
        let texture = create_texture(device.d3d_device(), &desc, initial.as_ref())?;
        Ok(Self {
            texture,
            device,
            size,
            initialized: AtomicBool::new(initial.is_some()),
        })
    }
}

fn packed_stride(size: PhysSize) -> Result<usize> {
    if size.is_empty() {
        return Err(Error::new(
            E_INVALIDARG,
            "BGRA texture dimensions must be nonzero",
        ));
    }
    size.w
        .checked_mul(BYTES_PER_PIXEL)
        .map(|bytes| bytes as usize)
        .ok_or_else(|| {
            Error::new(
                E_INVALIDARG,
                "BGRA texture row exceeds the D3D11 pitch range",
            )
        })
}

fn required_bytes(height: u32, pitch: usize, row_bytes: usize) -> Option<usize> {
    (height.checked_sub(1)? as usize)
        .checked_mul(pitch)?
        .checked_add(row_bytes)
}

fn upload_pitch(size: PhysSize, image: &CpuImage) -> Result<u32> {
    if image.size != size {
        return Err(Error::new(
            E_INVALIDARG,
            "Image dimensions must match the texture",
        ));
    }
    let row_bytes = packed_stride(size)?;
    let pitch = u32::try_from(image.stride)
        .map_err(|_| Error::new(E_INVALIDARG, "Image stride exceeds the D3D11 pitch range"))?;
    let necessary = required_bytes(size.h, image.stride, row_bytes)
        .ok_or_else(|| Error::new(E_INVALIDARG, "Image buffer size overflow"))?;
    if image.stride < row_bytes || image.data.len() < necessary {
        return Err(Error::new(
            E_INVALIDARG,
            "Image buffer or stride does not cover all BGRA rows",
        ));
    }
    Ok(pitch)
}

fn bgra_desc(size: PhysSize) -> Result<D3D11_TEXTURE2D_DESC> {
    packed_stride(size)?;
    Ok(D3D11_TEXTURE2D_DESC {
        Width: size.w,
        Height: size.h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        ..Default::default()
    })
}

fn crop_box(size: PhysSize, region: ScreenRect) -> Result<D3D11_BOX> {
    let bounds = ScreenRect::new(0, 0, size.w, size.h);
    if region.is_empty() || !bounds.contains_rect(&region) {
        return Err(Error::new(E_INVALIDARG, "The crop is outside the texture"));
    }
    Ok(D3D11_BOX {
        left: region.x as u32,
        top: region.y as u32,
        front: 0,
        right: region.right() as u32,
        bottom: region.bottom() as u32,
        back: 1,
    })
}

fn create_texture(
    device: &ID3D11Device,
    desc: &D3D11_TEXTURE2D_DESC,
    initial: Option<&D3D11_SUBRESOURCE_DATA>,
) -> Result<ID3D11Texture2D> {
    let mut texture = None;
    // SAFETY: Each caller describes a one-subresource, non-multisampled texture.
    // Optional initial data has a validated row layout and lives throughout creation.
    unsafe { device.CreateTexture2D(desc, initial.map(std::ptr::from_ref), Some(&mut texture)) }?;
    texture.ok_or_else(|| Error::new(E_UNEXPECTED, "D3D11 returned no texture"))
}

/// Reads all pixels or a texture-local region without changing the source's alpha encoding.
///
/// # Safety
///
/// The texture must contain defined pixels and have no outstanding mapping or
/// draw session. The caller must synchronize any writes outside this module.
pub(crate) unsafe fn read_bgra_texture(
    device: &GfxDevice,
    source: &ID3D11Texture2D,
    region: Option<ScreenRect>,
) -> Result<CpuImage> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: The texture is live and the descriptor is writable.
    let owner = unsafe {
        source.GetDesc(&mut desc);
        source.GetDevice()
    }?;
    if &owner != device.d3d_device()
        || desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
        || desc.MipLevels != 1
        || desc.ArraySize != 1
        || desc.SampleDesc.Count != 1
        || desc.SampleDesc.Quality != 0
    {
        return Err(Error::new(
            E_INVALIDARG,
            "Readback requires a single BGRA8 subresource on this device",
        ));
    }

    let bounds = ScreenRect::new(0, 0, desc.Width, desc.Height);
    let region = region.unwrap_or(bounds);
    let source_box = crop_box(bounds.size(), region)?;
    let size = region.size();
    let stride = packed_stride(size)?;
    let capacity = stride
        .checked_mul(size.h as usize)
        .ok_or_else(|| Error::new(E_OUTOFMEMORY, "Texture readback size overflow"))?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(capacity).map_err(|_| {
        Error::new(
            E_OUTOFMEMORY,
            "Could not allocate the texture readback buffer",
        )
    })?;
    let mut staging_desc = bgra_desc(size)?;
    staging_desc.Usage = D3D11_USAGE_STAGING;
    staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
    let staging = create_texture(device.d3d_device(), &staging_desc, None)?;

    device.with_immediate_context(|context| {
        // SAFETY: Both unmapped resources belong to the context's device and have the
        // same format and sample count. The checked source box fits the staging texture.
        unsafe {
            context.CopySubresourceRegion(&staging, 0, 0, 0, 0, source, 0, Some(&source_box))
        };
        let mapped = StagingRead::map(context, &staging)?;
        mapped.copy_rows(size.h, stride, &mut bytes)?;
        Ok(CpuImage {
            size,
            stride,
            data: bytes,
        })
    })
}

struct StagingRead<'a> {
    context: &'a ID3D11DeviceContext,
    texture: &'a ID3D11Texture2D,
    mapped: D3D11_MAPPED_SUBRESOURCE,
}

impl<'a> StagingRead<'a> {
    fn map(context: &'a ID3D11DeviceContext, texture: &'a ID3D11Texture2D) -> Result<Self> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: The freshly created staging texture has CPU_ACCESS_READ. The immediate
        // context is locked for the map, all CPU reads and the matching unmap.
        unsafe { context.Map(texture, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }?;
        Ok(Self {
            context,
            texture,
            mapped,
        })
    }

    fn copy_rows(&self, height: u32, stride: usize, bytes: &mut Vec<u8>) -> Result<()> {
        let pitch = self.mapped.RowPitch as usize;
        let data = self.mapped.pData.cast::<u8>();
        if data.is_null()
            || pitch < stride
            || required_bytes(height, pitch, stride).is_none_or(|end| end > isize::MAX as usize)
        {
            return Err(Error::new(E_UNEXPECTED, "Invalid mapped BGRA row layout"));
        }

        for row in 0..height as usize {
            // SAFETY: Map guarantees readable texel bytes at each row's checked offset.
            // The staging guard keeps the mapped subresource live for the copy.
            let pixels = unsafe { slice::from_raw_parts(data.add(row * pitch), stride) };
            bytes.extend_from_slice(pixels);
        }
        Ok(())
    }
}

impl Drop for StagingRead<'_> {
    fn drop(&mut self) {
        // SAFETY: This guard owns the successful read mapping at subresource zero,
        // and the same immediate-context lock is still held during drop.
        unsafe { self.context.Unmap(self.texture, 0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_padded_bgra_rows_without_trailing_padding() {
        let size = PhysSize::new(3, 2);
        let mut image = CpuImage {
            size,
            stride: 16,
            data: vec![0; 28],
        };
        assert_eq!(upload_pitch(size, &image).unwrap(), 16);
        image.data.pop();
        assert!(upload_pitch(size, &image).is_err());
        image.stride = 11;
        assert!(upload_pitch(size, &image).is_err());
        assert!(upload_pitch(PhysSize::new(2, 2), &image).is_err());
    }

    #[test]
    fn rejects_empty_dimensions_and_row_size_overflow() {
        assert!(packed_stride(PhysSize::new(0, 4)).is_err());
        assert!(packed_stride(PhysSize::new(5, 0)).is_err());
        assert!(packed_stride(PhysSize::new(u32::MAX, 1)).is_err());
        assert_eq!(required_bytes(2, usize::MAX, 4), None);
    }
}
