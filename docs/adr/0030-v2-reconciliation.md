# ADR 0030 · Pinlet v2 repository reconciliation

Baseline `c4f72da` on `m9-web-core`. The v2 additions use the existing v1
names and module boundaries.

| Name in the design | Repository name or location | M9 action |
| --- | --- | --- |
| `LiveSource`, `WidgetMode`, `WidgetState`, `RefreshRate`, `SourceHealth`, `Interaction`, `WindowToken` | `pinlet-core/src/widget/state.rs` | Add the boxed Web source and accessors. |
| `Opacity`, `WidgetId`, `IdAllocator::seed_after`, `WidgetRegistry`, `ResizeEdge`, `constrain_aspect`, `scaled_frame`, `hit_test` | Existing same-named APIs in `pinlet-core/src/widget/` | Reuse. The app seeds IDs through `AppController::seed_widget_ids_after`. |
| `PhysPoint`, `PhysSize`, `ScreenRect`, `MonitorInfo`, `VirtualDesktop::{clamp_rect_visible,monitor_for_rect}`, `CpuImage::crop` | Existing same-named APIs in `geometry/` and `image.rs` | Use physical pixels for window geometry and CSS pixels for Web regions. |
| `state.json` with `mode.Live.*` | `widget/persist.rs` defines `PersistedState` and `PersistedWidgetMode`; the mode is internally tagged as `kind: snapshot\|screen_region\|window` | Add a `kind: web_clip` mode with a `spec` field. Preserve the v1 modes and top-level `snapshots` index. |
| State-file store and topology repair | `pinlet-app/src/persist.rs` (`WidgetStore`, `Persistence`), `persist/restore.rs`, and core `controller/streams.rs` | Keep I/O in the existing store and value migration in core. Reuse the current restore order and desktop clamp. |
| `AppConfig`, `HotkeyConfig`, `HotkeySpec`, `HotkeyAction`, `ConfigStore` | `pinlet-core/src/config/{model,defaults,migrate,validate,store}.rs` and `hotkey/{spec,parse}.rs` | Extend the existing schema, defaults and hotkey validation. |
| Hotkey IDs and dispatch | Windows `hotkey.rs`, existing `ACTIONS` table and `action_index` | Reserve IDs 4 and 5. Existing IDs 1–3 and temporary Escape retain their assignments. |
| `AppController`, `AppState`, `Lifecycle`, `Interactive` | `pinlet-core/src/controller/state.rs`; transition code in `reducer.rs`, `widgets.rs`, `streams.rs` | Add `WebState` alongside the existing screen-selection region and use the existing controller context. |
| `AppEvent`, `WidgetEvent`, `WidgetAction`, `TrayCommand` | `pinlet-core/src/controller/event.rs` | Extend existing enums with the new data. |
| `AppCommand`, `ExportSource`, `TrayMenuModel`, `WidgetPatch` | `pinlet-core/src/controller/command.rs` | Extend at the core definition. HAL re-exports the shared types. |
| `capabilities.rs::PlatformCapabilities` | Defined in core `controller/state.rs`, re-exported by `pinlet-platform/src/capabilities.rs` | Add fields at the definition. |
| `Platform`, `PlatformPaths`, `ClipboardService`, `PlatformRuntime` | Existing HAL types in `pinlet-platform`; Windows construction in `runtime::WindowsShell::platform_with_capture`, directory resolution in `paths::resolve` | Wire the Null services and compute paths without starting a web engine. |
| `ScreenCapturer`, `CaptureStream`, `WindowOverlayEngine`, `TrayService`, `UiHost`, `EventSink`, `UiWaker`, `Painter` | Existing same-named traits in `pinlet-platform` and `pinlet-ui/src/painter.rs` | Keep v1 contracts. Add `get_text` to `ClipboardService` with its documented default. |
| `executor.rs`, `widget_proc.rs`, class `PinletWidget` | `pinlet-app/src/executor.rs`, Windows `overlay/{widget_proc,widget_window}.rs` | Keep native v1 window construction and route M9 Web commands through the executor stub. |
| `SettingsChange`, `CliArgs`, `WindowsPlatform::new` | `pinlet-ui/src/settings/model.rs::SettingsChange`, `pinlet-app/src/cli.rs::Options`, `WindowsShell::start` and `platform_with_capture` | Use the existing names for later stages. |
| `scripts/check-file-size`, `measure-memory.ps1`, ADR 0023 | Both size guards exist as `.ps1` and `.sh`. The memory harness and `0023-m8-idle-performance.md` exist. | Add the report and JS limit to both size guards. Compare the M9 idle build with the measured M8 baseline. |

## Assumptions

| ID | Finding |
| --- | --- |
| A0 | The table above records the v1 entry points, type locations and serialized names used by v2. Core owns shared reducer data so the HAL can depend on core. |
| A1 | The v1 envelope is `schema_version: 1`, `widgets`, and an optional `snapshots` array. The v1 decoder also accepts version-zero and unversioned objects. The migration additionally accepts the pre-versioned bare array and keeps v1 entries as JSON values. |
| A2 | The UI thread has an STA via `WinRtScope::sta()` with `RoInitialize(RO_INIT_SINGLETHREADED)` on WGC-capable builds. The folder picker uses a scoped STA through `ComScope`. Capture workers use MTA. M10 must explicitly ensure STA on the web path on builds that skip WGC initialization. |
| A3 | The size report measured `reducer.rs` at 467, `executor.rs` at 439, `widget_proc.rs` at 351 and `widget/state.rs` at 195 lines. The 535-line `widget_window.rs` is outside the M9 change path. No preparatory split is needed for M9. |
| A4 | The Windows backend pins `windows = "=0.62.2"`. `cargo tree -d -p pinlet-platform-windows` shows no duplicate `windows` or `windows-core`. Recheck the resolved graph when M10 introduces WebView2. |
