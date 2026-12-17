# ADR 0008 — Core geometry and widget behavior

- Rectangle edges use widened arithmetic. Empty rectangles contribute no
  area to a union, and spans and origins saturate at their public type limits.
  Equal monitor candidates follow platform order. Placement preserves spans
  fully covered by monitor bounds and uses the best monitor for off-screen
  rectangles. The work area remains metadata for callers.
- BGRA crops require an image-local rectangle within the image and accept
  padded rows. Buffer checks return a typed error from `crop`. The infallible
  constructor and RGBA conversion return empty output when their buffer
  cannot be represented or allocated. A zero-width source yields unit scale.
- Corners occupy square zones. Below three corner widths on either axis,
  edge hits choose the nearest side with horizontal edges winning ties.
  Edge thickness is capped to retain a body pixel. Normal input outside
  the client rectangle resolves to the body zone.
- Side resizes keep the opposite edge midpoint, and corner resizes project the
  proposed size onto the aspect ratio while keeping the opposite corner. Wheel
  zoom adds the step in source-size units and preserves the integer-pixel
  center. Zoom rounds dimensions within the source-relative bounds and skips
  invalid steps. Opacity uses the default step for negative or nonfinite input.
- Allocation starts at ID one and reserves zero as an exhaustion result.
  Replacing an existing widget retains its registry order.
- The configuration namespace re-exports only the widget defaults required
  by the §3.2 signature. `CoreError` is defined with the image operations and
  re-exported from the crate root for the §3.1 signature.
- The versioned state schema records geometry, window hints, and settings.
  Display IDs, window handles, and current source health are transient.
  Reconstruction derives scale and takes an already resolved live source.
  The snapshot index stores widget IDs and derives `snapshots/w-NNNN.png`
  paths relative to the cache directory.
