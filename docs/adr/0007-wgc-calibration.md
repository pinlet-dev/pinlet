# ADR 0007 · Borderless window capture and crop calibration

## Capture and fallback

On build 22000 or newer, a startup MTA thread requests
`GraphicsCaptureAccessKind::Borderless` with the system WinRT API. Only an
`Allowed` result enables window capture. The tray stays responsive during the
request and screen-region capture is available while it is pending. The
probe cancels a request that stays pending for 15 seconds. The Windows SDK
ABI projection keeps the pinned `windows` feature list intact.

Each session sets and reads back `IsBorderRequired = false` before starting.
Failure to set or read that value disables WGC for this process and sends
existing WGC subscriptions through the same screen-region fallback. Other
session or frame-processing errors fall back for the affected widget. The
reducer reuses the original physical selection, preserves the widget's frame
and pause state, and starts a normal screen stream. Windows applies the
system's capture policy, including any indicator required by a separate app
capturing the same source. [Microsoft border and consent behavior](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession.isborderrequired?view=winrt-26100)

WGC uses a two-buffer free-threaded frame pool and copies the calibrated
crop into the shared D3D11 device's widget texture. A retained frame from
that pool permits manual refresh of static content. The common frame
scheduler coalesces notifications. The UI loop checks whether an active
source is minimized every 500 ms. CPU readback is used by the calibration
tests and explicit exports.

## Pixel origin

`LiveSource::Window.crop` is relative to the DWM extended-frame origin.
`crop_for_window` takes the selection in physical desktop coordinates.

- If `ContentSize` equals `DWMWA_EXTENDED_FRAME_BOUNDS`, subtract the
  extended-frame origin from the selection.
- If the size equals `GetWindowRect` and that rectangle contains the
  extended frame, subtract the outer origin. This adds
  `extended.origin - outer.origin` to the window-relative crop.
- An ambiguous size or selection outside the visible frame yields an empty
  crop. During a resize, the widget keeps its last frame until a full crop
  fits. A calibration that stays ambiguous past the window's frame deadline
  goes through screen-region fallback after about two seconds.

During restore, the OS can deliver a queued minimized thumbnail after
`IsIconic` already reports the window as restored. The probe received a
219 × 39 thumbnail while the extended-frame bounds were 442 × 310 px.
The stream keeps its existing frame pool for that thumbnail. When a
matching resized frame arrives, it uses any valid crop in the overlap
before releasing the old buffers and recreating the pool (recorded in local verification logs).

## Observed result

On Windows 11 build 26300 at 144 DPI, a framed synthetic window had an
outer size of 460 × 310 px and a DWM extended-frame size of 442 × 301 px.
The WGC item and frame both measured 442 × 301 px. The crop used the
extended-frame origin with no added inset. The two-color test crop matched
all 3,456 RGB pixels of the unobscured reference. The same capture kept
updating under a synthetic occluder. Eight consecutive runs passed manual
refresh, minimize, restore, resize and close. [Windows probe](../testing-windows.md#milestone-7--step-1) (detailed measurements recorded in local verification logs).

The outer-origin branch is covered by unit tests with signed desktop
coordinates. Windows 10 enters the screen-region path by the build gate.
A Windows 10 VM and mixed-DPI hardware checks are pending.

## Startup restoration and display mode changes

- Load `state.json` and decode any cached PNGs on the existing I/O worker
  before dispatching `Boot`. The reducer creates widgets at `Boot` when the
  splash is skipped, or when the splash finishes or is interrupted. Registered
  desktop geometry continues to update while startup or the splash is pending.
- Schema 1 is the write format. An unversioned file or version 0 uses the same
  records with the derived `scale` and snapshot index optional. A well-formed
  document can recover its valid entries in saved order. The first valid record
  for a repeated ID wins. If startup encounters a newer schema, widget state
  writes are disabled for that session to preserve the newer file.
- Use the first eligible window in z-order whose title contains the nonempty
  hint after lowercase conversion. When a matching source exists while the
  access probe is pending, only its capture subscription waits. A missing
  window or denied access uses the original physical fallback region, mapped
  to a current display. A later state save records the active source mode.
- Snapshots use the ID-derived PNG path even if the cache index is absent.
  Decode must succeed at the saved source size. An indexed live cache can
  supply the initial frame until capture starts. Closing the last restored
  widget writes an empty session through the normal debounce.
- Reopen desktop outputs on display mode notifications. A 180° rotation can
  keep the same monitor bounds, so the notification still cancels an active
  selection. Both live and one-shot capture reject non-identity rotation in
  the shared duplication opener and use `BitBlt`.
