# ADR 0014 · M3 GPU foundation

- A process-wide weak reference serializes first acquisition and lets the
  graphics device drop with its last owner. Device creation selects the
  default hardware adapter and obtains its DXGI factory through that adapter.
  The shared device enables D3D11 immediate-context protection. Direct
  DXGI and D3D accesses which share rendering resources also use the
  multithreaded Direct2D factory lock.
  [Microsoft's Direct2D threading guidance](https://learn.microsoft.com/en-us/windows/win32/direct2d/multi-threaded-direct2d-apps)
- A surface retains its window's RAII owner on the UI thread and owns a reference
  to the graphics device. Its composition swap chain has two BGRA8 buffers
  with premultiplied alpha, stretch scaling, and flip-sequential presentation.
  A draw session balances BeginDraw and EndDraw. Presentation requires a
  completed session. Resizing releases the Direct2D target before changing
  buffers and restores a drawable target on retry.
- `DCompositionCreateDevice3` creates the composition device so the surface
  can use `IDCompositionVisual3`. `WindowSurface::set_opacity` accepts any
  value in `0.0..=1.0` for the visual. The widget model applies its own
  `Opacity` minimum. The helper commits the change without drawing or
  presenting another frame.
  [Microsoft's visual opacity API](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nf-dcomp-idcompositionvisual3-setopacity%28float%29)
- Drawing and text use DIPs. The surface reads the HWND DPI for each draw
  and keeps buffer dimensions in physical pixels. DirectWrite caches text
  formats for the selected Segoe family.
- A frame texture holds a physical region's straight-alpha BGRA8 bytes.
  Upload accepts padded rows and readback copies only pixel bytes from the
  mapped staging pitch. A newly allocated frame requires initialization
  before it can be read.
