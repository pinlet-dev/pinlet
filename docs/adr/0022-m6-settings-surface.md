# ADR 0022 — Settings pages and actions

- Settings shares the controller's configuration, capability, and hotkey
  types through `pinlet-core`. Layout takes client DIPs and uses the same
  geometry for painting and input. The caller supplies elapsed time for
  focus animations and can query the 44 DIP title area, close intent, and
  pointer capture.
- Each control edit emits the full current configuration. Browsing emits
  `PickSaveDir`, and the returned path goes through the same configuration
  queue. The supplied system palette is used for the System preference.
  Saved slider values keep their precision until edited. An existing custom
  refresh rate remains available alongside the standard rates.
- The per-spec hotkey callback is matched to the originating capture request.
  A retry of the same chord can be issued once its previous result returns.
  Existing bindings on other rows are checked locally.
- Widget rows retain their input identity across snapshot updates.
  Keyboard focus reveals the row in the scroll viewport. Since
  `TrayCommand::ShowWidget` already toggles one widget, the host drains
  `take_visibility_actions` alongside `take_changes`. The other row actions
  and Close all use the settings change queue.
- About reads version, license, and repository metadata from Cargo. This
  checkout has no repository URL configured, so the page shows an
  unavailable link status. Opening links belongs to the window host.
- The Win32 message loop waits for the earliest animation, persistence or
  capture retry deadline. A high-resolution waitable timer serves finite
  waits with the message wait's finite timeout as a fallback. The loop drops
  the timer and waits indefinitely when it has no deadlines.

Run `cargo test --locked -p pinlet-ui settings::tests` to exercise the pages,
input routing, and host callbacks with the recording painter.
