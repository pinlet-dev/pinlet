# ADR 0020 · M5 live presentation and recovery

- The UI loop drains native frame IDs after handling queued app commands.
  It clears each subscription's pending flag and passes its newest shared
  GPU crop to the widget. The renderer reuses the Direct2D bitmap while the
  crop texture is the same. An inactive widget keeps its last texture.
- A capture job checks its subscription before issuing a GPU write. Pause
  disables automatic writes and a stopped subscription closes that gate
  before the UI freezes its texture. Stream status events expire with
  their subscription, even if the widget restarts with the same ID.
- Windows draws native popup menus in their own windows. Capture writes
  pause from the time the widget menu opens until its action runs against
  the saved crop. The monitor workers reopen their capture outputs after
  the popup leaves the compositor. A pointer-only DXGI update leaves the
  pending refresh intact. The existing one-shot GDI fallback can fill a crop
  when the desktop stays static.
  [Microsoft TrackPopupMenuEx reference](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-trackpopupmenuex)
- The top-level hidden broadcast window registers for the current Windows
  session. Pinlet links the two WTS SDK exports directly to keep the
  windows crate feature list fixed. Wake and unlock invalidate duplication
  interfaces before streams reopen. A display broadcast also invalidates
  output interfaces so a rotation can change the backend even when bounds
  stay the same.
  [Microsoft WTS registration](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/nf-wtsapi32-wtsregistersessionnotification)
- Device replacement rebuilds the existing HWND's composition surface.
  Snapshot cache reads run on the IO worker and the UI uploads pixels only
  while the new surface has no frame. The PNG for an explicit Live-to-Snapshot
  switch replaces the earlier cache entry for that widget. A paused or
  manual stream with no cached image waits for an explicit refresh after loss.
