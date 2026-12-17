# ADR 0006 · Settings window backdrop

## Decision

Keep the premultiplied DirectComposition settings surface on all supported
Windows builds. On build 22621 and later with DWM composition enabled, extend
the frame through the whole client area and request `DWMSBT_TRANSIENTWINDOW`
with `DWMWA_SYSTEMBACKDROP_TYPE`. The UI paints its theme surface at 55% alpha
over the material. The DWM dark attribute follows the resolved appearance.

Use the solid treatment on older builds, when composition is unavailable, or
when applying the material fails. The UI paints its theme surface at 96% alpha
with a one-physical-pixel border. The DirectComposition visual clips the
surface to an 8 DIP rounded rectangle. Both paths keep the same input and DPI
layout.

## Composition probe

The native probe puts a synthetic striped window under a
`WS_EX_NOREDIRECTIONBITMAP` window that uses the settings composition path.
On Windows 11 build 26300 at 144 DPI, the DWM query returned
`DWMSBT_TRANSIENTWINDOW (3)`. The maximum red-channel stripe contrast measured
112 with the underlay exposed, 50 through ordinary translucency, and 0 through
the requested material. The material retained a mean red-channel difference
of 20 between the two broad halves of the underlay. The Release settings HWND
also returned backdrop type 3.

The headless painter test checks the 96% fill and physical-pixel border. The
native settings test disables the backdrop capability on the Windows 11 host
and exercises the resulting window, including resizing and resource teardown.
Windows 10 version 2004 still needs its own VM check.

[Windows test procedure](../testing-windows.md#milestone-6--step-3)
