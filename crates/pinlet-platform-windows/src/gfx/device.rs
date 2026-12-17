use std::sync::{Arc, Mutex, Weak};

use windows::{
    core::{Error, Interface, Result},
    Win32::{
        Foundation::{E_FAIL, HMODULE},
        Graphics::{
            Direct2D::{
                D2D1CreateFactory, ID2D1Device, ID2D1Factory1, ID2D1Multithread,
                D2D1_FACTORY_TYPE_MULTI_THREADED,
            },
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{
                D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
            },
            DirectWrite::{DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED},
            Dxgi::{IDXGIAdapter, IDXGIDevice, IDXGIFactory2},
        },
    },
};

static ACTIVE_DEVICE: Mutex<Weak<GfxDevice>> = Mutex::new(Weak::new());

/// Shared Direct3D, Direct2D, and DirectWrite resources for active GPU users.
pub struct GfxDevice {
    d2d_device: ID2D1Device,
    d2d_lock: ID2D1Multithread,
    _d2d_factory: ID2D1Factory1,
    dwrite_factory: IDWriteFactory,
    dxgi_factory: IDXGIFactory2,
    dxgi_device: IDXGIDevice,
    immediate: ID3D11DeviceContext,
    d3d_device: ID3D11Device,
}

impl GfxDevice {
    /// Creates the hardware device on first use. The cache never holds a strong reference.
    pub fn acquire() -> Result<Arc<Self>> {
        let mut cached = ACTIVE_DEVICE
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(device) = cached.upgrade() {
            return Ok(device);
        }
        let device = Arc::new(Self::create()?);
        *cached = Arc::downgrade(&device);
        Ok(device)
    }

    /// Replaces the shared device on the UI thread. Existing owners can release
    /// the lost device independently of the new generation.
    pub(crate) fn rebuild(lost: &Arc<Self>) -> Result<Arc<Self>> {
        let mut cached = ACTIVE_DEVICE
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(device) = cached.upgrade() {
            if !Arc::ptr_eq(&device, lost) && !device.is_removed() {
                return Ok(device);
            }
        }
        let device = Arc::new(Self::create()?);
        *cached = Arc::downgrade(&device);
        Ok(device)
    }

    pub(crate) fn is_removed(&self) -> bool {
        // SAFETY: The D3D11 interface is owned by this live device and the method
        // only queries its removal status.
        unsafe { self.d3d_device.GetDeviceRemovedReason() }.is_err()
    }

    pub(crate) fn removed_active() -> Option<Arc<Self>> {
        let active = ACTIVE_DEVICE
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .upgrade();
        active.filter(|device| device.is_removed())
    }

    fn create() -> Result<Self> {
        let mut d3d_device = None;
        let mut immediate = None;
        // SAFETY: The default adapter is selected with the hardware driver type and no software
        // module. Both output pointers refer to initialized writable COM option slots.
        unsafe {
            D3D11CreateDevice(
                None::<&IDXGIAdapter>,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                Some(&mut immediate),
            )
        }?;
        let d3d_device =
            d3d_device.ok_or_else(|| Error::new(E_FAIL, "D3D11 device was not returned"))?;
        let immediate = immediate
            .ok_or_else(|| Error::new(E_FAIL, "D3D11 immediate context was not returned"))?;
        let protected: ID3D11Multithread = immediate.cast()?;
        // SAFETY: The context hasn't been published and the driver validates the setting.
        let protection_enabled = unsafe {
            let _ = protected.SetMultithreadProtected(true);
            protected.GetMultithreadProtected().as_bool()
        };
        if !protection_enabled {
            return Err(Error::new(
                E_FAIL,
                "D3D11 immediate context is not multithread-protected",
            ));
        }

        let dxgi_device: IDXGIDevice = d3d_device.cast()?;
        // SAFETY: These live interfaces belong to this device. GetParent queries the owning factory.
        let dxgi_factory: IDXGIFactory2 = unsafe { dxgi_device.GetAdapter()?.GetParent() }?;
        // SAFETY: The factory options are absent. The multithreaded factory serializes D2D calls.
        let d2d_factory: ID2D1Factory1 =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None) }?;
        let d2d_lock: ID2D1Multithread = d2d_factory.cast()?;
        // SAFETY: The live DXGI device came from the same BGRA-capable D3D11 device.
        let d2d_device = unsafe { d2d_factory.CreateDevice(&dxgi_device) }?;
        // SAFETY: Requests the DirectWrite factory interface with the supported shared factory type.
        let dwrite_factory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }?;

        Ok(Self {
            d2d_device,
            d2d_lock,
            _d2d_factory: d2d_factory,
            dwrite_factory,
            dxgi_factory,
            dxgi_device,
            immediate,
            d3d_device,
        })
    }

    pub(crate) fn d3d_device(&self) -> &ID3D11Device {
        &self.d3d_device
    }

    pub(crate) fn dxgi_factory(&self) -> &IDXGIFactory2 {
        &self.dxgi_factory
    }

    pub(crate) fn dxgi_device(&self) -> &IDXGIDevice {
        &self.dxgi_device
    }

    pub(crate) fn d2d_device(&self) -> &ID2D1Device {
        &self.d2d_device
    }

    pub(crate) fn dwrite_factory(&self) -> &IDWriteFactory {
        &self.dwrite_factory
    }

    /// Serializes direct D3D/DXGI access with D2D's implicit access to the same resources.
    pub(crate) fn with_resource_lock<R>(&self, operation: impl FnOnce() -> R) -> R {
        // SAFETY: The lock comes from this multithreaded factory. The guard leaves on this thread.
        unsafe { self.d2d_lock.Enter() };
        let _guard = ResourceLock(&self.d2d_lock);
        operation()
    }

    pub(crate) fn with_immediate_context<R>(
        &self,
        operation: impl FnOnce(&ID3D11DeviceContext) -> R,
    ) -> R {
        self.with_resource_lock(|| operation(&self.immediate))
    }
}

struct ResourceLock<'a>(&'a ID2D1Multithread);

impl Drop for ResourceLock<'_> {
    fn drop(&mut self) {
        // SAFETY: This guard balances the preceding Enter call on the same thread.
        unsafe { self.0.Leave() };
    }
}
