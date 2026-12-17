# ADR 0010 — Reducer, HAL, and splash contracts

- The reducer owns shared event and command payloads. HAL modules re-export
  those types at their documented interface paths so the dependency graph
  stays acyclic.
- `AppController::new` accepts the documented configuration and desktop.
  Capability discovery, the system motion preference, timestamps, config
  repair notifications, and resolved saved widgets arrive as explicit inputs.
  The selection command leaves the freeze-frames and window catalog for
  the executor to supply.
- Pending restores are applied when the splash finishes or is interrupted.
  A restore seeds the widget ID allocator. The original live source stays in
  memory while a widget is a snapshot. A restored snapshot can derive its
  initial live region from its saved frame origin and source dimensions.
  During selection, a display change cancels the overlay before remapping
  and persisting widget placement.
- File-plus-clipboard exports use two requests with distinct IDs. A file request
  with no directory delegates the Pictures path to the executor. Shutdown
  persists the widget list before closing it, and stops all streams before
  destroying windows.
- The §3.5 event variants stay intact. The reducer exposes dedicated inputs
  for optimistic widget creation failure and for restarting live capture
  after backend recovery or resume. Native device, window, and clipboard
  work belongs to the executor and backend.
- The pure splash uses a 1300-ms reference timeline. The glow peaks at
  780 ms and settles by 900 ms. Reduced motion uses the specified 400-ms
  static scene with 150-ms fades. The interruption fade lasts 120 ms from
  the opacity at the skip time. Tween sampling uses elapsed time and
  prebuilt keyframes.
