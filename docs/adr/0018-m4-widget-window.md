# ADR 0018 · M4 native widget window

- Programmatic placement uses `SWP_NOSENDCHANGING` in addition to the
  §4.1.3 flags. On the local Windows build, default position processing
  applied the 32 × 32 px tracking minimum to an 8 × 8 px initial crop.
  Suppressing that message for explicit placements keeps initial pins,
  reset and wheel zoom exact. Interactive resizes retain the 32 px
  tracking minimum. The initial position is verified and retried once.
  [SetWindowPos flags](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowpos)
- On Windows 11, request small DWM corners and suppress the DWM border
  with `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE`. The system border covered
  the hover hairline at 144 DPI. DirectComposition supplies 4 DIP corners
  on Windows 10 and if the Windows 11 corner request fails. The clip
  converts the radius to physical pixels at the current window DPI.
  [DWM border and corner attributes](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute)
- The Win32 owner takes a snapshot at the source size and presents it
  before showing the window. At native size the renderer selects nearest
  neighbor in both axes. When scaled it uses linear interpolation
  during the native resize loop and high-quality cubic after the loop.
- The window procedure resizes and presents immediately on a client-size
  change. Geometry events come from completed native move and resize
  loops. The application owns the widget model and the wheel step.
