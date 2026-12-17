# ADR 0031 · M9 domain and migration decisions

- Core defines `WebCreate`, geometry commits, navigation actions, ingress IDs
  and replies. The HAL re-exports these payloads and owns its service traits and
  errors. `AppConfig.web` is a boxed `WebConfig` with the same TOML shape. This
  keeps the existing `SettingsChange::Config(AppConfig)` signature and enum
  size budget. Adding `ExportSource::Image` makes the source non-`Copy`.
  The executor moves resolved image pixels to the same export queue.
- The state store uses the existing `PersistedWidgetMode` tags. Web clips
  use `{"kind":"web_clip","spec":…}`. The migration validates web entries at
  the JSON-value boundary, keeping v1 entries and snapshot order intact.
  The IO worker publishes the original bytes as `state.json.v1.bak` with
  the existing no-replace atomic writer before replacing the state file.
  Future files move to a no-replace timestamped path. A failed move leaves
  the original file protected. Restored clips stay dormant when the HAL is
  unavailable. Startup pacing belongs to the real web engine.
- `PortalInput` has no host monitor scale. A caller selects the §3.7
  fallback with `PortalGeometry::with_zoom_fallback`. The raster budget
  accounts for the final integer ceil, and invalid direct geometry inputs
  are bounded before arithmetic. At ingress, a partially overhanging CSS
  region is intersected with the viewport before the eight-pixel check.
- URL validation lowercases the scheme and host, checks bracketed IPv6
  and numeric ports, and rejects ambiguous authority delimiters. It
  preserves Unicode host spelling without IDNA conversion. URL debug
  output includes only the host. Request IDs are nonempty ASCII tokens
  made of letters, digits, `-`, `_` and `.`. Framing errors discard the
  remainder of that push because a bad length has no resynchronization marker.
- Cookie policies intersect with the local companion policy. An unknown
  policy maps to `Off`. Cookie debug output omits names, domains, paths and
  values. The CSS builder rejects rule delimiters, control characters,
  comments, at-rules and dangling escapes in selectors. It only inserts CSS
  as style text.
- `clip.refresh_cookies.ack` carries the count of matching widgets in t66.
  `WebCommand::Shutdown` represents t75 and leaves companion preferences
  intact. M9 placement uses the heuristic because ingress events carry
  browser metrics. The pure placement function also accepts measured
  viewport geometry for a future native probe.
- The picker owns the release modifiers. The default creation path pins
  the selection regardless of those modifiers. Geometry events shared
  with v1 use a final commit. The future host supplies live resize commits.
  Reset Viewport resets the saved size. The initial title hint identifies
  the automatic title until a widget name differs from that hint.
- M9 reserves hotkey IDs 4 and 5 and detects conflicting bindings in core.
  The Windows executor continues to register the three v1 shortcuts.
  The reserved Cargo `web` feature uses the same Null services in M9.
  Each Web command logs the M9 message and the first shows a toast.
- Numeric Web config bounds with no range in the design are 0–365 days
  for session-cookie promotion, 0–1440 minutes for checkpointing, 64–16384
  MiB for the profile threshold and 0–86400 seconds for hidden suspension.
  Extra Chromium extension IDs must contain 32 lowercase characters in
  the range a–p.
