# ADR 0015 · M3 one-shot desktop capture

- Each capture request acquires the shared GPU device lazily. The capturer
  matches the requested HMONITOR against outputs on that device's adapter.
  Desktop Duplication requires a device on the output's adapter, so outputs
  on other adapters use GDI. Each output has a 100 ms frame wait budget,
  including any pointer-only updates. The acquired-frame guard releases the
  frame before its duplication interface drops.
  [Desktop Duplication requirements](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutput1-duplicateoutput)
- Region capture requires a nonempty rectangle wholly inside the requested
  monitor. DXGI translates the rectangle to output-local pixels and reads
  back only that rectangle. GDI passes the signed virtual-desktop origin to
  BitBlt and copies a top-down 32-bit DIB after flushing GDI. Captured images
  are packed BGRA8 with opaque alpha. A full-desktop request fails if any
  monitor fails both capture paths.
- Debug builds accept PINLET_FORCE_GDI=1 and skip creation of the shared GPU
  device for that capture. The same GDI path handles unavailable, rotated,
  or timed-out DXGI outputs.
- The window catalog preserves EnumWindows order, discards candidates whose
  DWM visibility or bounds cannot be read, and keeps eligible windows with
  empty titles. The title limit counts Unicode scalar values after decoding
  UTF-16.
- FrameNotification groups repeated producer updates behind one pending
  flag. The existing WM_APP_FRAME message is reserved for the eventual
  live capture consumer.
