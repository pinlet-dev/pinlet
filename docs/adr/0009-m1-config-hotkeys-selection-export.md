# ADR 0009 — Configuration, selection, and export behavior

- Each save syncs its own same-directory file ending in `.tmp` before
  replacing the destination. Exclusive creation and a process-wide mutex
  keep concurrent stores consistent. A failed write cleans up its staging
  file, and an interrupted process cannot block subsequent saves.
- Recovery stages the defaults before moving the damaged file to
  `.bad-<unix>`. A timestamp collision advances to the next available
  numeric suffix. The backup retains the original bytes, including invalid
  UTF-8.
- Missing schema versions and version zero migrate to schema one. Newer
  versions return a typed error. Existing valid TOML with migrated or clamped
  values returns a warning and a repaired configuration for the caller to
  save. Loading it preserves the text on disk.
- Global hotkeys accept case-insensitive components in any order. Meta maps
  to Win, and Esc maps to Escape. Repeated modifiers and multiple keys are
  invalid. F1–F24 accept zero modifiers or Shift alone.
- A drag clamps both endpoints to the anchor monitor, including its
  exclusive right and bottom as possible boundary endpoints. Release uses
  the actual cursor position and rejects dimensions below the minimum.
  HUD placement takes a monitor-scaled gap in physical pixels and flips
  each axis independently before clamping inside the monitor.
- PNG preserves straight alpha. JPEG uses the RGB channels, the configured
  50–100 quality range, and a `.jpg` suffix. Filenames can use supplied
  Gregorian time or UTC Unix seconds, within years 0001–9999.
- The locked [`jpeg-encoder 0.6.1` manifest](https://github.com/vstroebel/jpeg-encoder/blob/d85bc4c329b1d9060e1c87ac8fff79a48cc4c734/Cargo.toml#L6)
  declares `(MIT OR Apache-2.0) AND IJG`. The cargo-deny license exception
  covers that package and exact version. The README acknowledges the
  Independent JPEG Group as required by the
  [upstream transform notice](https://github.com/vstroebel/jpeg-encoder/blob/d85bc4c329b1d9060e1c87ac8fff79a48cc4c734/src/fdct.rs#L28-L39).
