# ADR 0021 — Platform-neutral controls and splash painting

- The UI surface receives client-local DIPs. Its caller supplies a monotonic
  millisecond clock, mirrors the pointer grab, and calls the focus manager's
  animation tick while a 120 ms tween is running.
- Borrowed list entries use stable node IDs in back-to-front paint order and
  focus order. Tab and Shift+Tab wrap. Plain arrow keys move focus in that
  order when the focused control has no action for the key. A popup paints
  above the stack and wins hit testing while its dropdown has focus.
- Vertical stacks stretch children across the available width. A horizontal
  stack reduces preferred widths proportionally when space is tight. Lists
  reveal keyboard selection, and dropdowns reuse list scrolling for popups.
- Hotkey recording checks the core key rules. The host supplies app-local and
  system conflict results, taking its own existing registrations into account.
  The originating request identifies each result, so a canceled result cannot
  replace the current binding even if the user records the same keys again.
  A candidate replaces the current binding after a successful probe.
  Plain Esc cancels, and plain Backspace submits the configured default through
  the same probe. Plain Tab and Shift+Tab remain focus navigation.
- Splash corners are inset by half the stroke so the 2 DIP brackets fit inside
  the 520 DIP surface. The card uses a dark, theme-specific gradient and an
  8% white wash. The halo uses one radial brush and three rounded strokes.
  Window opacity applies to the whole frame after a transparent clear.

Run `cargo test --locked -p pinlet-ui` for the headless UI and splash cases,
including painter layer ordering and DIP geometry at different backend scales.
