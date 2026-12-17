//! The documented WinRT authorization gate for borderless capture.

use std::{
    ffi::c_void,
    marker::PhantomData,
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use windows::{
    core::{IInspectable_Vtbl, IUnknown, Interface, Result, GUID, HRESULT, HSTRING},
    Graphics::Capture::{GraphicsCaptureAccessKind, GraphicsCaptureSession},
    Win32::System::WinRT::{
        RoGetActivationFactory, RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
        RO_INIT_SINGLETHREADED, RO_INIT_TYPE,
    },
};

const ACCESS_TIMEOUT: Duration = Duration::from_secs(15);
const ACCESS_POLL: Duration = Duration::from_millis(50);
const ALLOWED: i32 = 4;
const STARTED: i32 = 0;

pub(crate) const fn supported_build(build: u32) -> bool {
    build >= 22_000
}

/// Balances WinRT initialization on the same thread, including S_FALSE.
pub(crate) struct WinRtScope(PhantomData<Rc<()>>);

impl WinRtScope {
    pub(crate) fn sta() -> Result<Self> {
        Self::initialize(RO_INIT_SINGLETHREADED)
    }

    fn initialize(apartment: RO_INIT_TYPE) -> Result<Self> {
        // SAFETY: The guard balances this successful initialization on its calling thread.
        unsafe { RoInitialize(apartment) }?;
        Ok(Self(PhantomData))
    }
}

impl Drop for WinRtScope {
    fn drop(&mut self) {
        // SAFETY: This thread owns the corresponding successful RoInitialize call.
        unsafe { RoUninitialize() };
    }
}

/// Called from the background access worker or the standalone diagnostic.
pub(crate) fn probe(build: u32) -> std::result::Result<(), String> {
    if !supported_build(build) {
        return Err(format!(
            "Borderless window capture requires Windows 11 (build {build})"
        ));
    }
    let _winrt = WinRtScope::initialize(RO_INIT_MULTITHREADED).map_err(|e| e.to_string())?;
    if !GraphicsCaptureSession::IsSupported().map_err(|e| e.to_string())? {
        return Err("Windows Graphics Capture is unavailable in this session".into());
    }
    let operation =
        request_borderless().map_err(|e| format!("RequestAccessAsync(Borderless): {e}"))?;
    let info = operation.cast::<AsyncInfo>().map_err(|e| e.to_string())?;
    let deadline = Instant::now() + ACCESS_TIMEOUT;
    loop {
        let mut status = STARTED;
        // SAFETY: The SDK IAsyncInfo property writes one initialized 32-bit AsyncStatus.
        unsafe { (info.vtable().status)(info.as_raw(), &mut status).ok() }
            .map_err(|e| e.to_string())?;
        if status != STARTED {
            break;
        }
        if Instant::now() >= deadline {
            // SAFETY: The live IAsyncInfo belongs to our own outstanding authorization request.
            let _ = unsafe { (info.vtable().cancel)(info.as_raw()) };
            return Err("The borderless capture permission request timed out".into());
        }
        thread::sleep(ACCESS_POLL);
    }
    let mut access = -1;
    // SAFETY: This SDK specialization writes one 32-bit AppCapabilityAccessStatus.
    let result = unsafe { (operation.vtable().get_results)(operation.as_raw(), &mut access).ok() };
    // SAFETY: This probe owns both interfaces and observed a terminal status.
    let _ = unsafe { (info.vtable().close)(info.as_raw()) };
    result.map_err(|e| format!("Borderless capture permission: {e}"))?;
    if access == ALLOWED {
        Ok(())
    } else {
        Err(format!(
            "Borderless capture permission was not granted (status {access})"
        ))
    }
}

fn request_borderless() -> Result<AccessOperation> {
    let name = HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureAccess");
    // SAFETY: The named runtime class implements this SDK activation factory interface.
    let factory: CaptureAccessStatics = unsafe { RoGetActivationFactory(&name) }?;
    let mut operation = std::ptr::null_mut();
    // SAFETY: RequestAccessAsync takes this SDK enum and returns an owned interface reference.
    unsafe {
        (factory.vtable().request_access_async)(
            factory.as_raw(),
            GraphicsCaptureAccessKind::Borderless,
            &mut operation,
        )
        .ok()?;
        windows::core::Type::from_abi(operation)
    }
}

// The Windows 26100 SDK projections for these three interfaces. windows 0.62.2
// gates RequestAccessAsync on a namespace outside architecture §1.2. The unused
// ABI slots keep their SDK positions without importing that namespace.
#[derive(Clone)]
#[repr(transparent)]
struct CaptureAccessStatics(IUnknown);

// SAFETY: The wrapper owns one COM pointer and the IID and vtable match IGraphicsCaptureAccessStatics.
unsafe impl Interface for CaptureAccessStatics {
    type Vtable = CaptureAccessStaticsVtable;
    const IID: GUID = GUID::from_u128(0x743ed370_06ec_5040_a58a_901f0f757095);
}

#[derive(Clone)]
#[repr(transparent)]
struct AccessOperation(IUnknown);

// SAFETY: The SDK specialization for IAsyncOperation<AppCapabilityAccessStatus>
// is an IInspectable pointer with this IID and the three entries below.
unsafe impl Interface for AccessOperation {
    type Vtable = AccessOperationVtable;
    const IID: GUID = GUID::from_u128(0x827caf42_5fe6_5b5b_84ce_c44834134d3d);
}

#[derive(Clone)]
#[repr(transparent)]
struct AsyncInfo(IUnknown);

// SAFETY: The wrapper owns one COM pointer with the IAsyncInfo IID and matching vtable.
unsafe impl Interface for AsyncInfo {
    type Vtable = AsyncInfoVtable;
    const IID: GUID = GUID::from_u128(0x00000036_0000_0000_c000_000000000046);
}

#[repr(C)]
struct CaptureAccessStaticsVtable {
    base: IInspectable_Vtbl,
    request_access_async: unsafe extern "system" fn(
        *mut c_void,
        GraphicsCaptureAccessKind,
        *mut *mut c_void,
    ) -> HRESULT,
}

#[repr(C)]
struct AccessOperationVtable {
    base: IInspectable_Vtbl,
    put_completed: usize,
    completed: usize,
    get_results: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

#[repr(C)]
struct AsyncInfoVtable {
    base: IInspectable_Vtbl,
    id: usize,
    status: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    error_code: usize,
    cancel: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    close: unsafe extern "system" fn(*mut c_void) -> HRESULT,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_10_is_rejected_before_requesting_capture_access() {
        assert!(probe(19_041).unwrap_err().contains("requires Windows 11"));
        assert!(!supported_build(21_999));
        assert!(supported_build(22_000));
    }
}
