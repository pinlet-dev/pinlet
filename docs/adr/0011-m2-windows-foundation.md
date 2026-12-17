# ADR 0011 · M2 Windows foundation

- The pinned `windows` bindings expose `RtlGetVersion` behind features outside
  §1.2. Bind the single `ntdll` function with the SDK's `RTL_OSVERSIONINFOW`
  layout. The build check includes 19041. The startup gate and dialog are M2
  step 2. [Microsoft's version structure](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/ns-wdm-_osversioninfow)
- The startup DPI call accepts access denied when the calling thread already
  has the Per-Monitor V2 context. It reports other failures. Enumeration
  requires a Per-Monitor V2 caller after process setup so virtualized bounds
  cannot reach the core. Empty monitor bounds are skipped. Failed bounds or
  DPI queries fail the snapshot. Unavailable refresh data and driver values
  0 or 1 use the core's unknown rate of `0.0`. Identical origins are ordered by
  numeric monitor handle after sorting by Y and X. The Windows desktop probe
  compares the monitor query to `GetDpiForWindow` on each monitor.
  [Microsoft's process DPI API](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setprocessdpiawarenesscontext)
  [Microsoft's monitor DPI API](https://learn.microsoft.com/en-us/windows/win32/api/shellscalingapi/nf-shellscalingapi-getdpiformonitor)
- Read `AppsUseLightTheme` as a DWORD in the current user's profile. If the
  value is missing, use the light theme. Return unexpected registry and
  animation-query failures to the caller.
- A `WindowClass` registers on its first successful use and keeps the
  process-local atom. `GWLP_USERDATA` holds one reference to its state. Each
  active callback retains another reference. `WM_NCDESTROY` detaches the slot
  and invalidates the owner even during a nested callback.
- The resource script assigns app and tray icon IDs 101, 102, and 103 and gets
  its version strings from the Cargo package. Placeholder icons are checked in
  as PNG and multi-frame ICO files. Resource compilation runs only for Windows
  targets.
