# ADR 0034 · Viewport lock and clip coordinates

The portal derives scale from the physical client width divided by the
CSS clip width. Core geometry computes the raster size, the snapped
translation and the scale applied by DirectComposition. The visual
translation is inside the scaled visual, then clipped in physical
client coordinates. The chrome draws above the clipping visual.

Live drag and the Ctrl+wheel settling period update the visual tree
with the last committed raster scale. Final updates the controller
rasterization and the composition transform. Shift-drag changes the
selected region while keeping the starting scale. The resize event
persists the revised region and frame together.

The controller turns off monitor scale detection and reasserts a zoom
factor of 1.0 on completion of navigation. M10 sets its constant
logical bounds once using `USE_RASTERIZATION_SCALE`. The runtime
calculates physical bounds from those dimensions and the requested
rasterization scale. The core physical geometry remains the source of
the crop and preview dimensions. [WebView2 controller bounds modes](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controller3)

WebView2 can publish intermediate CSS sizes during a rasterization-scale
change. Before the first navigation, M10 also locks the layout dimensions
with the embedded desktop `Emulation.setDeviceMetricsOverride` call.
Device-scale override is zero so the real DPR follows rasterization.
The call leaves visible view size under controller control and keeps
the DirectComposition clipping path. Both setup completions arrive via
the existing event sink before navigation. [Chromium emulation contract](https://chromedevtools.github.io/devtools-protocol/tot/Emulation/#method-setDeviceMetricsOverride)

Document-start injection installs the configured gutter policy,
overscroll behavior, and clip selectors. For a zero-gutter source
using TransparentGutter, the host uses the per-document hide rules
to keep WebView2's desktop scrollbar from reserving space. A positive
gutter retains the source width through the transparency rules.
Scroll restoration is best effort for the top-level document. Nested
scroll containers follow the page's startup behavior.
[Native viewport evidence](0037-web-spikes.md)
