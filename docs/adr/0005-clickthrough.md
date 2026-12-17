# ADR 0005 · Widget click-through

## Decision

Enable click-through by adding `WS_EX_LAYERED | WS_EX_TRANSPARENT` with
`SetWindowLongPtrW`, then call `SetWindowPos(SWP_FRAMECHANGED)` and reassert
`WDA_EXCLUDEFROMCAPTURE`. Initialize the layer by calling
`SetLayeredWindowAttributes` with `LWA_ALPHA` and 255. User opacity
stays on the DirectComposition visual and changes with a compositor commit.
[Microsoft's layered window behavior](https://learn.microsoft.com/en-us/windows/win32/winmsg/window-features)

If a Win32 call fails while applying the layered path, restore the
original styles and switch to `HTTRANSPARENT` with an empty window
region. The empty region lets the system skip the popup even when the
window procedure cannot supply a hit-test result to the caller. Clearing
the region restores input and shows the existing texture.
[Hit testing across threads](https://devblogs.microsoft.com/oldnewthing/20101230-00/?p=11873) ·
[Window region ownership](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowrgn)

## Local result

On December 5, 2026, the signed-in Windows 11 build 26300 desktop ran the
native probe on one 2560 × 1600 display at 144 DPI. With layering enabled,
`WindowFromPoint` on a separate thread selected the underlying test window. The widget's
center pixel stayed identical and `WDA_EXCLUDEFROMCAPTURE` remained set.
Clearing the styles restored the widget as the hit target. The probe
temporarily allowed capture of the synthetic image for pixel sampling.

Forcing the region path on the same host hid the widget's pixels and
selected the lower test window. Clearing the region restored the pixels
and hit target. The local build uses the layered path by default.

The M4 Step 2 Release probe also used `WindowFromPoint` from a separate
process. It selected the lower fixture while click-through was on and
returned to the widget after the normal extended styles were restored.

Windows 10 version 2004 and physical clicks through a widget into
another process are still pending. The automatic fallback handles
Win32 call failures. A build that reports success but loses composition
still needs a compatibility decision based on its probe results.

[Native probe and desktop review procedure](../testing-windows.md#milestone-4--step-1)
