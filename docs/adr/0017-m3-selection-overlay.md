# ADR 0017 · M3 selection overlay

- The executor enumerates displays and snapshots the window catalog before
  opening the shared graphics device and taking the desktop freeze-frames.
  Keeping that device alive through overlay creation avoids constructing
  two devices during one hotkey action. A mismatched monitor or frame size
  aborts the selection.
- Each popup owns a DComp surface and a Direct2D view of its frozen D3D11
  texture. The full CPU frame drops after upload. The completed rectangle
  is read back from that texture before the session drops its windows and
  graphics resources. The shell then unregisters Escape and trims the
  working set before delivering the outcome.
- The window procedure records input on the owner thread. The shell draws
  dirty windows after draining the message batch, so repeated moves do
  not produce separate presentations. The active cursor follows the
  overlay under it, while a drag stays on its starting monitor.
- Focus loss to another popup in the same session leaves it active.
  External focus loss can cancel once the popups have been visible for
  300 ms. A refused foreground request leaves the mouse and temporary
  Escape paths available.
  [Microsoft's focus-message contract](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-killfocus)
- The shell supplies the frozen crop directly to the executor on the UI
  thread along with the selection outcome. File and clipboard export can
  share the crop via Arc. The Windows app disables pinning for M3 so an
  ordinary release shows the milestone notice.
