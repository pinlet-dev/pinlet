# Pinlet — System Architecture & Implementation Blueprint

> **Working codename:** `Pinlet` (crate prefix `pinlet-`). Rename freely with a global find/replace before Milestone 1.
> **Audience:** project maintainers and contributors.
> **Document status:** v1.0 — Windows-first. Your brief listed 8 chapters but enumerated 7; I implemented all 7 as specified and added **Chapter 8 (Risk Register, Budgets, Definition of Done)**.

---

## 0. Decision Log (the forks, already resolved)

| # | Fork | **Decision** | One-line rationale |
|---|------|--------------|--------------------|
| D1 | Language / edition | **Rust 2021, stable toolchain, MSVC target** (`x86_64-pc-windows-msvc`) | Smallest static binary, best Win32/COM support via `windows` crate. |
| D2 | Windowing | **No winit / tao / GUI framework. Raw Win32 via `windows` crate** | Needed control (layered/DComp, `WM_NCHITTEST`, `WS_EX_NOACTIVATE`) is not exposed cleanly by wrappers; saves 1–3 MB. |
| D3 | Rendering for widgets, overlay, splash, settings | **Direct3D11 + DirectComposition + Direct2D + DirectWrite**, one shared GPU device | OS-provided DLLs ⇒ ~0 bytes added to exe; GPU alpha/opacity; 60 fps+. |
| D4 | Settings / splash UI | **Custom UI kit in pure Rust (`pinlet-ui`) drawing through a `Painter` trait**, Direct2D backend | No WebView2 (80–150 MB RSS while open), no egui/Slint (size, memory, license). Portable to macOS/Linux by writing another `Painter`. |
| D5 | Live capture, default backend | **DXGI Desktop Duplication**, one shared duplicator per monitor | No capture border, dirty-rect aware, 0 % CPU when screen is static. |
| D6 | Occlusion-proof capture | **Windows.Graphics.Capture (WGC) window-bound backend, used only if the border can be disabled (Win11)**; otherwise fall back to D5 | Never draws a yellow border around the user's apps. |
| D7 | Self-capture avoidance | **`SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`** on every Pinlet window | Prevents feedback loops; ⇒ **minimum OS = Windows 10 version 2004 (build 19041)**. |
| D8 | Selection UX | **Freeze-frame overlay, one overlay window per monitor, selection constrained to a single monitor** | Robust with mixed DPI; matches per-output capture. |
| D9 | Release gesture | **Mouse-release = pin immediately.** Hold `Ctrl` at release = copy to clipboard; hold `Shift` = save file | Preserves the "primary action is instant" requirement. |
| D10 | Hotkey API | **`RegisterHotKey` on a hidden message-only window** | Simplest, no hooks, no AV false-positives. |
| D11 | Tray | **`Shell_NotifyIconW` directly (v4 callbacks)** + native `TrackPopupMenuEx` menu | No dependency; handles Explorer restart. |
| D12 | Concurrency | **Single UI thread + capture worker threads + one lazy IO thread; `crossbeam-channel` + `PostMessageW` wake; no async runtime** | Minimal memory; deterministic. |
| D13 | Config | **TOML (`config.toml`) + JSON (`state.json` for widgets)**, atomic writes | Plain text, no lock-in. |
| D14 | Image codecs | **`png` + `jpeg-encoder` crates** (not the `image` crate) | Saves ~0.5–1 MB. |
| D15 | Packaging | **Inno Setup installer + portable ZIP**, built in GitHub Actions | ~2–4 MB installer; no MSI complexity. |
| D16 | License | **Dual `MIT OR Apache-2.0`**, DCO sign-off (no CLA) | Rust-ecosystem norm; patent grant via Apache. |
| D17 | Default hotkeys | `Ctrl+Alt+P` pin region · `Ctrl+Alt+L` toggle click-through on all widgets · `Ctrl+Alt+H` hide/show all widgets | Rarely claimed by other apps; all rebindable. |

---

# Chapter 1 — Technology Stack Selection and Lightweighting Justification

## 1.1 Crate selection (precise responsibilities)

| Responsibility | Crate / API | Version policy | Used in | Notes |
|---|---|---|---|---|
| Win32 / COM / DXGI / D3D11 / D2D / DWrite / DComp / WGC bindings | `windows` | Latest `0.6x`, **pin the exact minor in `Cargo.toml` and commit `Cargo.lock`** | `pinlet-platform-windows` only | Enable **only** the features listed in §1.2. Check docs.rs for exact signatures of the pinned version. |
| Serialization | `serde` (+`derive`) | `1` | core, ui | |
| TOML | `toml` | `0.8`/latest | core | Config file. Use `toml::to_string_pretty` for stable output. |
| JSON | `serde_json` | `1` | core | `state.json` (widget persistence). |
| Error types | `thiserror` | `2` | all libs | Typed errors in libraries. |
| Error context in binary | `anyhow` | `1` | `pinlet-app` only | Never in library crates. |
| Logging | `tracing`, `tracing-subscriber` (`default-features=false`, feature `fmt`), `tracing-appender` | latest | app | Rolling daily file in `%LOCALAPPDATA%\Pinlet\logs`, keep 3 files. |
| Channels | `crossbeam-channel` | `0.5` | core, platform-windows | Multi-producer, `select!`. |
| Bit flags | `bitflags` | `2` | core | Hotkey modifiers. |
| PNG encode/decode | `png` | `0.17` | core (export) | Encode screenshots, snapshot cache. |
| JPEG encode | `jpeg-encoder` | `0.6` | core (export) | Encode only. |
| Resource embedding (manifest, icon, version info) | `embed-resource` | `3` | `pinlet-app` build script | Embeds `app.rc` → manifest + `.ico`. |
| Property-based tests (dev) | `proptest` | latest | core (dev-dep) | Geometry & hit-test invariants. |
| Licenses / advisories (CI) | `cargo-deny`, `cargo-audit` | tool | CI | Enforce license allow-list. |
| Size analysis (CI) | `cargo-bloat` | tool | CI | Report only. |

**Explicitly rejected:** `winit`, `tao`, `wry`/WebView2, `egui`/`eframe`, `iced`, `slint`, `tauri`, `tokio`/`async-std`, `image`, `reqwest`/any networking crate (no telemetry, no network code at all), `chrono`, `regex`, `clap` (hand-rolled 3-flag parser).

## 1.2 `windows` crate feature list (the complete allow-list)

```toml
# crates/pinlet-platform-windows/Cargo.toml  (excerpt)
[target.'cfg(windows)'.dependencies.windows]
version = "0.61"   # PIN the real latest at Milestone 1; do not use "*".
default-features = false
features = [
  "Win32_Foundation",
  "Win32_Security",
  "Win32_Graphics_Gdi",
  "Win32_Graphics_Dwm",
  "Win32_Graphics_Direct3D",
  "Win32_Graphics_Direct3D11",
  "Win32_Graphics_Dxgi",
  "Win32_Graphics_Dxgi_Common",
  "Win32_Graphics_Direct2D",
  "Win32_Graphics_Direct2D_Common",
  "Win32_Graphics_DirectWrite",
  "Win32_Graphics_DirectComposition",
  "Win32_System_Com",
  "Win32_System_DataExchange",
  "Win32_System_LibraryLoader",
  "Win32_System_Memory",
  "Win32_System_ProcessStatus",
  "Win32_System_Registry",
  "Win32_System_Threading",
  "Win32_System_WinRT",
  "Win32_System_WinRT_Direct3D11",
  "Win32_System_WinRT_Graphics_Capture",
  "Win32_UI_HiDpi",
  "Win32_UI_Input_KeyboardAndMouse",
  "Win32_UI_Shell",
  "Win32_UI_Shell_Common",
  "Win32_UI_WindowsAndMessaging",
  "Graphics_Capture",
  "Graphics_DirectX",
  "Graphics_DirectX_Direct3D11",
  "Foundation",
]
```

## 1.3 Why this combination lands at "a few MB installer, tens of MB RAM"

**Binary size (targets, to be *measured* in M8 — not promises):**

| Component | Estimated contribution |
|---|---|
| Rust std + app code (`opt-level="s"`, `lto="fat"`, `codegen-units=1`, `panic="abort"`, `strip=true`) | 0.8–1.4 MB |
| `windows` crate (pruned features; COM vtables only for used interfaces) | 0.3–0.8 MB |
| `png` + `jpeg-encoder` + `toml` + `serde_json` + `tracing` | 0.5–0.9 MB |
| Direct2D / DirectWrite / D3D11 / DComp / DXGI / WGC | **0 MB** (OS DLLs, dynamically linked) |
| Icons + manifest | < 0.1 MB |
| **`pinlet.exe` total** | **≈ 1.8–3.2 MB** |
| **Inno Setup installer (LZMA2)** | **≈ 1.3–2.5 MB** (+~0.3 MB installer stub) |

This is comfortably inside "several MB to slightly more than ten MB". Release profile (put in the workspace root `Cargo.toml`):

```toml
[profile.release]
opt-level = "s"
lto = "fat"
codegen-units = 1
panic = "abort"
strip = "symbols"
debug = false
incremental = false

[profile.dev.package."*"]
opt-level = 1
```

Link with the static CRT so no VC++ redistributable is needed: `.cargo/config.toml` → `[target.x86_64-pc-windows-msvc] rustflags = ["-C", "target-feature=+crt-static"]`.

**Memory budget (targets, measured as *Private Working Set* in Task Manager "Details" tab):**

| State | Target | Why |
|---|---|---|
| Tray idle, **no widgets** | **≤ 12 MB** (expected 5–9 MB) | One thread, no GPU device created yet, no UI resources resident. |
| 1 live widget (≈ 800×500 px) | ≤ 45 MB | D3D11 device + DComp + one duplicator. |
| 3 live widgets (shared duplicator) | ≤ 65 MB | Textures are widget-sized crops, *not* monitor-sized copies. |
| Settings panel open | +15–25 MB transient | D2D/DWrite resources; freed on close. |
| Splash playing | +15–25 MB transient | Freed when it ends. |

The memory discipline rests on **five rules**:

1. **Lazy GPU:** `GfxDevice` (D3D11 + D2D + DWrite factories) is created on first use and held as `Arc<GfxDevice>`; when the last owner drops (no widgets, no settings, no splash), it is destroyed.
2. **On-demand UI:** Splash and Settings windows and *all* their D2D resources are created on open and dropped on close. After a drop, call `memtrim::trim()` (`HeapCompact` + `K32EmptyWorkingSet`).
3. **Crop-sized textures:** a widget's GPU texture is exactly the source region's size. Never retain monitor-sized frames after the selection overlay closes.
4. **Idle = zero wakeups:** UI thread blocks in `GetMessageW`/`MsgWaitForMultipleObjectsEx(INFINITE)`; duplicator threads block in `AcquireNextFrame`; no polling timers when nothing is animating.
5. **No runtime, no allocator tricks:** default Rust system allocator (`HeapAlloc`) — it returns memory to the OS well on Windows; no `mimalloc` (adds size).

## 1.4 Rendering decision for splash animation & settings panel

| Option | Binary size | Idle→open RAM | Frame rate / smoothness | Acrylic/blur | Complexity | Verdict |
|---|---|---|---|---|---|---|
| **Pure Win32 + GDI / `UpdateLayeredWindow`** | +0 | +2–5 MB | CPU-bound, no vsync, tears on large alpha windows | none | Low for splash, **very high** for a "modern" settings panel | Rejected |
| **Direct2D + DirectWrite + DirectComposition (custom UI kit)** | **+0 (OS DLLs) + ~150–250 KB our code** | **+15–25 MB** | **GPU, vsync, 60 fps+, per-pixel alpha** | Win11 DWM backdrop (documented API) | Medium (we write ~3 k lines of UI kit once) | **✅ DECISION** |
| WebView2 | +0 exe, but runtime dependency | **+80–150 MB** across 4–6 `msedgewebview2.exe` processes | Good | CSS | Low | Rejected (violates the anti-Electron memory principle; runtime install on some Win10 machines) |
| egui (glow/wgpu) | +3–9 MB | +40–100 MB (wgpu) | Good | Manual | Low | Rejected (size + memory) |
| Slint | +2–4 MB | +20–40 MB | Good | Manual | Low | Rejected (GPL / royalty-free / commercial licensing is awkward under MIT/Apache) |

**Definitive decision:** *Direct2D + DirectWrite + DirectComposition*, with all UI logic in the platform-neutral crate `pinlet-ui` drawing through a `Painter` trait (Chapter 3). The Windows crate provides `D2dPainter`. A future macOS/Linux port implements `Painter` over CoreGraphics / Cairo+Pango (or Skia) and re-uses 100 % of the splash timeline and settings UI.

**Acrylic/frosted glass:** Windows 11 22H2+ → `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW)` (documented). Windows 10 / 11 < 22H2 → graceful fallback to a solid surface at 96 % opacity with a 1 px hairline border. **No undocumented APIs** (`SetWindowCompositionAttribute`) are used.

---

# Chapter 2 — Complete Engineering Directory Tree

**Hard rule (CI-enforced by `scripts/check-file-size.ps1`/`.sh`):** no `.rs` file > **600 lines**; target ≤ 350. Every module has one responsibility, stated below.

```
pinlet/
├── Cargo.toml                         # [workspace], shared profile, [workspace.dependencies], [workspace.lints]
├── Cargo.lock                         # committed
├── rust-toolchain.toml                # channel = "stable", components = ["rustfmt","clippy"]
├── rustfmt.toml                       # max_width = 100, imports_granularity = "Module"
├── clippy.toml
├── deny.toml                          # cargo-deny: license allow-list (MIT, Apache-2.0, BSD-*, ISC, Unicode-*, Zlib)
├── .cargo/config.toml                 # crt-static for windows-msvc; xtask alias
├── .editorconfig
├── .gitattributes                     # * text=auto eol=lf ; *.ico binary ; *.rc eol=crlf
├── .gitignore
├── LICENSE-MIT
├── LICENSE-APACHE
├── README.md
├── CONTRIBUTING.md
├── CODE_OF_CONDUCT.md                 # Contributor Covenant 2.1
├── SECURITY.md
├── CHANGELOG.md                       # Keep-a-Changelog format
├── THIRD_PARTY_LICENSES.md            # generated by `cargo about` / xtask
│
├── .github/
│   ├── workflows/
│   │   ├── ci.yml                     # matrix: core+ui tests on ubuntu/macos/windows; full build+clippy+fmt on windows
│   │   ├── release.yml                # tag v* → build exe, zip, Inno installer, SHA256SUMS, GitHub Release
│   │   └── audit.yml                  # weekly cargo-audit + cargo-deny
│   ├── ISSUE_TEMPLATE/{bug_report.yml,feature_request.yml,port_request.yml}
│   ├── PULL_REQUEST_TEMPLATE.md
│   └── dependabot.yml
│
├── assets/
│   ├── icons/{app.ico,tray.ico,tray@2x.ico,app.png}
│   ├── fonts/                         # EMPTY by design: use system "Segoe UI Variable"/"Segoe UI" (no font embedding)
│   └── screenshots/                   # README images
│
├── installer/
│   ├── pinlet.iss                     # Inno Setup script (per-user install, no admin)
│   └── README.md
│
├── scripts/
│   ├── check-file-size.ps1
│   ├── check-file-size.sh
│   ├── measure-memory.ps1             # launches exe, samples PrivateWorkingSet, writes JSON
│   └── dpi-test-matrix.md             # manual test checklist
│
├── docs/
│   ├── architecture.md                # THIS document (normative architecture spec)
│   ├── porting-guide.md               # Chapter 6.3
│   ├── testing-windows.md             # manual QA matrix
│   ├── config-reference.md            # every config key, type, default
│   ├── privacy.md                     # "no network, no telemetry" statement
│   └── adr/
│       ├── 0001-no-gui-framework.md
│       ├── 0002-desktop-duplication-vs-wgc.md
│       ├── 0003-single-monitor-selection.md
│       └── 0004-painter-abstraction.md
│
├── xtask/                             # `cargo xtask <cmd>`: dist, installer, size-report, licenses
│   ├── Cargo.toml
│   └── src/main.rs
│
└── crates/
    │
    ├── pinlet-core/                   # PURE LOGIC. No OS APIs. Builds & tests on Linux/macOS/Windows.
    │   ├── Cargo.toml
    │   └── src/
    │       ├── lib.rs                 # re-exports; #![forbid(unsafe_code)]
    │       ├── error.rs               # CoreError, ConfigError, ExportError
    │       ├── geometry/
    │       │   ├── mod.rs
    │       │   ├── point_size.rs      # PhysPoint, PhysSize
    │       │   ├── rect.rs            # ScreenRect + ops (intersect, union, clamp, from_corners…)
    │       │   └── monitor.rs         # MonitorId, MonitorInfo, VirtualDesktop (negative coords, DPI)
    │       ├── config/
    │       │   ├── mod.rs
    │       │   ├── model.rs           # AppConfig and sub-structs
    │       │   ├── defaults.rs        # Default impls + constants
    │       │   ├── migrate.rs         # schema_version migrations
    │       │   ├── validate.rs        # clamp/repair out-of-range values
    │       │   └── store.rs           # load/save TOML, atomic write (tmp + rename), backup on parse error
    │       ├── hotkey/
    │       │   ├── mod.rs
    │       │   ├── spec.rs            # HotkeySpec, Modifiers, Key, HotkeyAction
    │       │   └── parse.rs           # "Ctrl+Alt+P" <-> HotkeySpec, Display
    │       ├── widget/
    │       │   ├── mod.rs
    │       │   ├── id.rs              # WidgetId + IdAllocator
    │       │   ├── opacity.rs         # Opacity newtype (0.20..=1.00), step logic
    │       │   ├── state.rs           # WidgetState, WidgetMode, LiveSource, Interaction, SourceHealth
    │       │   ├── hit_test.rs        # HitZone + hit_test() pure function
    │       │   ├── geometry.rs        # aspect-lock resize math, scale math, clamp-to-visible
    │       │   ├── registry.rs        # WidgetRegistry (HashMap + z-order + queries)
    │       │   └── persist.rs         # state.json schema (PersistedWidget) + snapshot cache index
    │       ├── selection/
    │       │   ├── mod.rs
    │       │   ├── drag.rs            # DragTracker: anchor/current → ScreenRect, min-size rule, clamp to monitor
    │       │   └── hud.rs             # HUD text formatting, hint strings
    │       ├── export/
    │       │   ├── mod.rs
    │       │   ├── naming.rs          # "Pinlet 2026-12-04 05-05-08.png" file naming
    │       │   ├── encode_png.rs
    │       │   └── encode_jpeg.rs
    │       ├── image.rs               # CpuImage { size, stride, BGRA8 premultiplied=false } + crop()
    │       └── controller/
    │           ├── mod.rs
    │           ├── event.rs           # AppEvent
    │           ├── command.rs         # AppCommand
    │           ├── state.rs           # Lifecycle, InteractionState, AppState
    │           └── reducer.rs         # AppController::handle(event) -> Vec<AppCommand>  (pure, unit-tested)
    │
    ├── pinlet-ui/                     # PLATFORM-NEUTRAL UI: painter trait, animation, splash script, settings UI
    │   ├── Cargo.toml                 # depends on pinlet-core only
    │   └── src/
    │       ├── lib.rs
    │       ├── painter.rs             # Painter trait, Color, Brush, TextStyle, Rect (f32, DIP)
    │       ├── theme.rs               # Theme tokens (light/dark), spacing, radii
    │       ├── easing.rs              # Easing curves (cubic-bezier solver, standard presets)
    │       ├── timeline.rs            # Timeline<T> keyframes / segment sampler
    │       ├── input.rs               # UiInput events (pointer, wheel, key), UiCursor
    │       ├── splash/
    │       │   ├── mod.rs
    │       │   └── script.rs          # SplashTimeline::sample(t_ms) -> SplashFrame; draw_splash(&mut dyn Painter,…)
    │       ├── kit/
    │       │   ├── mod.rs             # Widget trait (UiNode), focus & hover manager
    │       │   ├── layout.rs          # simple vertical/horizontal stack layout
    │       │   ├── label.rs
    │       │   ├── button.rs
    │       │   ├── toggle.rs
    │       │   ├── slider.rs
    │       │   ├── dropdown.rs
    │       │   ├── hotkey_capture.rs
    │       │   ├── list.rs
    │       │   └── scroll.rs
    │       └── settings/
    │           ├── mod.rs             # SettingsUi::new(config, widgets) / handle_input / paint / take_changes
    │           ├── model.rs           # SettingsChange enum, WidgetRow view-model
    │           ├── nav.rs             # sidebar nav
    │           └── pages/{general.rs,hotkeys.rs,widgets.rs,export.rs,active_widgets.rs,about.rs}
    │
    ├── pinlet-platform/               # THE HAL: traits only (no implementations). Depends on core (+ui for UiHost).
    │   ├── Cargo.toml
    │   └── src/
    │       ├── lib.rs                 # Platform struct bundling all services
    │       ├── capture.rs             # ScreenCapturer, CaptureStream, FrameSink, CaptureSource, StreamStatus
    │       ├── hotkey.rs              # GlobalHotkeyManager, HotkeyError
    │       ├── overlay.rs             # WindowOverlayEngine, SelectionRequest, WidgetWindowSpec, WidgetPatch
    │       ├── tray.rs                # TrayService, TrayMenuModel, TrayCommand
    │       ├── clipboard.rs           # ClipboardService
    │       ├── autostart.rs           # AutostartService
    │       ├── ui_host.rs             # UiHost (splash + settings windows lifecycle)
    │       ├── paths.rs               # PlatformPaths
    │       ├── events.rs              # EventSink trait, UiWaker
    │       └── capabilities.rs        # PlatformCapabilities
    │
    ├── pinlet-platform-windows/       # WINDOWS IMPLEMENTATION. All `unsafe` lives here.
    │   ├── Cargo.toml
    │   └── src/
    │       ├── lib.rs                 # WindowsPlatform::new() -> Platform ; #![deny(unsafe_op_in_unsafe_fn)]
    │       ├── win_util/
    │       │   ├── mod.rs
    │       │   ├── wstr.rs            # UTF-16 helpers
    │       │   ├── lparam.rs          # GET_X_LPARAM/GET_Y_LPARAM (SIGNED!), LOWORD/HIWORD
    │       │   ├── raii.rs            # OwnedHwnd, OwnedHandle, OwnedHdc, ComScope
    │       │   └── wndclass.rs        # register-once window class helper + wndproc trampoline (GWLP_USERDATA)
    │       ├── runtime/
    │       │   ├── mod.rs
    │       │   ├── dpi.rs             # SetProcessDpiAwarenessContext, per-window DPI helpers
    │       │   ├── message_loop.rs    # Main loop (MsgWaitForMultipleObjectsEx), animation tick driver
    │       │   ├── hidden_window.rs   # message-only window: WM_HOTKEY, WM_APP_*, TaskbarCreated, WM_DISPLAYCHANGE
    │       │   ├── single_instance.rs # named mutex + "bring-up" message to the running instance
    │       │   ├── waker.rs           # UiWaker: PostMessageW(WM_APP_WAKE)
    │       │   └── memtrim.rs         # HeapCompact + K32EmptyWorkingSet
    │       ├── system/
    │       │   ├── mod.rs
    │       │   ├── os_version.rs      # RtlGetVersion build number gates
    │       │   ├── theme.rs           # light/dark (registry AppsUseLightTheme), accent color
    │       │   ├── motion.rs          # SPI_GETCLIENTAREAANIMATION
    │       │   └── backdrop.rs        # DWM backdrop/corner/dark-mode attributes
    │       ├── monitors.rs            # EnumDisplayMonitors + GetDpiForMonitor → VirtualDesktop
    │       ├── hotkey.rs              # impl GlobalHotkeyManager
    │       ├── tray.rs                # impl TrayService
    │       ├── autostart.rs           # HKCU\Software\Microsoft\Windows\CurrentVersion\Run
    │       ├── clipboard.rs           # CF_DIB(V5) + registered "PNG" format
    │       ├── paths.rs               # SHGetKnownFolderPath: RoamingAppData, LocalAppData, Pictures
    │       ├── gfx/
    │       │   ├── mod.rs
    │       │   ├── device.rs          # GfxDevice: D3D11 (multithread-protected), DXGI, D2D factory/device, DWrite
    │       │   ├── composition.rs     # DCompDevice, per-window CompositionTarget/Visual/SwapChain helper
    │       │   ├── surface.rs         # WindowSurface: resize, begin_draw/end_draw, present
    │       │   ├── d2d_painter.rs     # impl pinlet_ui::Painter for D2D device context
    │       │   ├── text.rs            # DWrite text format cache + measurement
    │       │   └── texture.rs         # FrameTexture (BGRA crop texture) + readback to CpuImage
    │       ├── capture/
    │       │   ├── mod.rs             # impl ScreenCapturer (WindowsCapturer)
    │       │   ├── hub.rs             # CaptureHub: refcounted per-monitor duplicators, subscriber list
    │       │   ├── dxgi_dup.rs        # Desktop Duplication worker thread
    │       │   ├── gdi_poll.rs        # BitBlt fallback worker (≤5 fps), also single-shot fallback
    │       │   ├── wgc_window.rs      # Windows.Graphics.Capture window-bound backend
    │       │   ├── window_catalog.rs  # z-ordered visible top-level windows snapshot (cloaked/minimized filtered)
    │       │   └── notify.rs          # coalescing frame-ready notification (AtomicBool + PostMessageW)
    │       ├── overlay/
    │       │   ├── mod.rs             # impl WindowOverlayEngine (WindowsOverlay)
    │       │   ├── selection_window.rs# per-monitor overlay window (create, input, teardown)
    │       │   ├── selection_render.rs# freeze-frame + dim + cutout + crosshair + HUD drawing
    │       │   ├── widget_window.rs   # widget window creation/styles/DComp setup
    │       │   ├── widget_proc.rs     # wndproc: NCHITTEST, wheel, sizing, DPI, context menu
    │       │   ├── widget_render.rs   # draw FrameTexture + hover border + status badge
    │       │   └── context_menu.rs    # widget right-click menu
    │       └── ui_host/
    │           ├── mod.rs             # impl UiHost
    │           ├── splash_window.rs
    │           └── settings_window.rs # custom-frame window hosting pinlet_ui::SettingsUi
    │
    └── pinlet-app/                    # BINARY. Wires core + platform. Thin.
        ├── Cargo.toml                 # [[bin]] name = "pinlet"; build = "build.rs"
        ├── build.rs                   # embed-resource: app.rc
        ├── app.rc                     # icon + manifest + VERSIONINFO
        ├── app.manifest               # PerMonitorV2, longPathAware, supportedOS (Win10/11), UTF-8 code page, asInvoker
        └── src/
            ├── main.rs                # parse CLI, single-instance gate, bootstrap, run
            ├── cli.rs                 # --autostart, --no-splash, --quit, --log-level
            ├── logging.rs             # tracing init (file appender, panic hook)
            ├── bootstrap.rs           # build Platform, load config, build AppController
            ├── executor.rs            # CommandExecutor: AppCommand -> Platform trait calls
            ├── export_worker.rs       # IO thread (lazy): encode PNG/JPEG, write files, config writes
            └── windows_entry.rs       # #[cfg(windows)] glue (compile_error! on other OS until ported)
```

### Crate dependency graph (acyclic, enforced by review)

```
pinlet-app ──► pinlet-platform-windows ──► pinlet-platform ──► pinlet-core
     │                    │                        │
     │                    └────────────────────────┼──► pinlet-ui ──► pinlet-core
     └─────────────────────────────────────────────┴──► pinlet-ui, pinlet-core
```

### `app.manifest` (authoritative content)

```xml
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="Pinlet.App" version="1.0.0.0"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/> <!-- Windows 10 / 11 -->
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    </windowsSettings>
  </application>
</assembly>
```


---

# Chapter 3 — Core Domain Model and Strongly-Typed Interface Contracts

> **How to treat this chapter:** type, enum, field and trait-method signatures are **normative**. Inherent `impl` blocks are given as *signature + contract comment*; implement the bodies and tests in the milestone named in the comment. Do not rename or reorder public items without updating this document.
> **Coordinate convention (global invariant):** *Every* `ScreenRect`/`PhysPoint` in core, platform and app code is in **physical pixels in the Windows virtual-desktop coordinate space** (origin = top-left of the primary monitor; secondary monitors left/above have **negative** coordinates). DPI scale factors are used **only** when drawing UI chrome (HUD text, borders, hit-test thickness). Never store DIPs in a model type.

## 3.1 Geometry (`pinlet-core/src/geometry`)

```rust
// geometry/point_size.rs
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PhysPoint { pub x: i32, pub y: i32 }

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PhysSize { pub w: u32, pub h: u32 }

impl PhysSize {
    pub const fn new(w: u32, h: u32) -> Self { Self { w, h } }
    pub fn is_empty(&self) -> bool;            // w == 0 || h == 0            (M1)
    pub fn area(&self) -> u64;                 // w as u64 * h as u64         (M1)
    pub fn aspect(&self) -> Option<f32>;       // None if h == 0              (M1)
}
```

```rust
// geometry/rect.rs
/// Axis-aligned rectangle, physical pixels, virtual-desktop coordinates.
/// `x`,`y` may be negative. `w`,`h` are unsigned. Right/bottom are EXCLUSIVE.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ScreenRect { pub x: i32, pub y: i32, pub w: u32, pub h: u32 }

impl ScreenRect {
    pub const fn new(x: i32, y: i32, w: u32, h: u32) -> Self { Self { x, y, w, h } }
    /// Normalizes any two corner points (drag in any direction). Width = |bx-ax|, height = |by-ay|.  (M1)
    pub fn from_corners(a: PhysPoint, b: PhysPoint) -> Self;
    pub fn right(&self) -> i64;                          // x as i64 + w as i64 (no overflow)       (M1)
    pub fn bottom(&self) -> i64;                         //                                         (M1)
    pub fn size(&self) -> PhysSize;                      //                                         (M1)
    pub fn origin(&self) -> PhysPoint;                   //                                         (M1)
    pub fn center(&self) -> PhysPoint;                   //                                         (M1)
    pub fn is_empty(&self) -> bool;                      //                                         (M1)
    pub fn area(&self) -> u64;                           //                                         (M1)
    pub fn contains_point(&self, p: PhysPoint) -> bool;  // half-open interval                     (M1)
    pub fn contains_rect(&self, r: &ScreenRect) -> bool; //                                         (M1)
    pub fn intersect(&self, o: &ScreenRect) -> Option<ScreenRect>; // None if empty intersection   (M1)
    pub fn union(&self, o: &ScreenRect) -> ScreenRect;   //                                         (M1)
    pub fn translate(&self, dx: i32, dy: i32) -> ScreenRect;       // saturating                    (M1)
    /// Rect expressed relative to `origin` (subtract). Used for monitor-local / window-local crops. (M1)
    pub fn to_local(&self, origin: PhysPoint) -> ScreenRect;
    /// Moves (never resizes) so the rect lies inside `bounds`; if larger than bounds, shrinks to fit. (M1)
    pub fn clamp_inside(&self, bounds: &ScreenRect) -> ScreenRect;
}
```

```rust
// geometry/monitor.rs
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MonitorId(pub u64);   // Windows: HMONITOR value. Stable only within a display configuration.

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub id: MonitorId,
    pub name: String,            // e.g. "\\\\.\\DISPLAY2"
    pub bounds: ScreenRect,      // full monitor rect, physical px, may have negative x/y
    pub work_area: ScreenRect,   // excludes taskbar
    pub dpi: u32,                // effective DPI (96, 120, 144, 168, 192 …)
    pub scale: f32,              // dpi as f32 / 96.0   (1.0, 1.25, 1.5, 1.75, 2.0 …)
    pub is_primary: bool,
    pub refresh_hz: f32,         // 0.0 if unknown → treat as 60.0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VirtualDesktop { pub monitors: Vec<MonitorInfo> }

impl VirtualDesktop {
    pub fn bounds(&self) -> ScreenRect;                            // union of all monitors   (M1)
    pub fn primary(&self) -> Option<&MonitorInfo>;                 //                         (M1)
    pub fn monitor_at(&self, p: PhysPoint) -> Option<&MonitorInfo>;//                         (M1)
    /// Monitor with the largest intersection area; falls back to nearest by center distance. (M1)
    pub fn monitor_for_rect(&self, r: &ScreenRect) -> Option<&MonitorInfo>;
    pub fn get(&self, id: MonitorId) -> Option<&MonitorInfo>;      //                         (M1)
    /// Pulls a rect fully onto the visible desktop (used after display changes / restore).     (M1)
    pub fn clamp_rect_visible(&self, r: &ScreenRect) -> ScreenRect;
}
```

```rust
// image.rs
/// CPU-side image. Format is ALWAYS BGRA8, straight (non-premultiplied) alpha, top-down.
#[derive(Clone, Debug)]
pub struct CpuImage { pub size: PhysSize, pub stride: usize, pub data: Vec<u8> }
impl CpuImage {
    pub fn new_zeroed(size: PhysSize) -> Self;                                 // (M1)
    pub fn crop(&self, r: &ScreenRect) -> Result<CpuImage, CoreError>;        // r is image-local (M1)
    pub fn to_rgba8(&self) -> Vec<u8>;                                          // for encoders  (M1)
}
```

## 3.2 Widget model (`pinlet-core/src/widget`)

```rust
// widget/id.rs
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WidgetId(pub u64);
impl std::fmt::Display for WidgetId { /* "w-0001" */ }

#[derive(Debug, Default)]
pub struct IdAllocator { next: u64 }
impl IdAllocator { pub fn alloc(&mut self) -> WidgetId; pub fn seed_after(&mut self, max_seen: WidgetId); } // (M1)
```

```rust
// widget/opacity.rs
/// Window opacity. Invariant: 0.20 <= value <= 1.00. NaN is replaced by 1.0.
#[derive(Copy, Clone, Debug, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Opacity(f32);
impl Opacity {
    pub const MIN: f32 = 0.20;
    pub const MAX: f32 = 1.00;
    pub const DEFAULT_STEP: f32 = 0.05;
    pub fn new(v: f32) -> Self;                       // clamps                         (M1)
    pub fn get(self) -> f32;                          //                                (M1)
    /// `notches` = wheel notches (positive = up = more opaque). Result is clamped and
    /// snapped to the nearest 0.01 to avoid float drift.                              (M1)
    pub fn stepped(self, notches: i32, step: f32) -> Self;
}
impl Default for Opacity { fn default() -> Self { Opacity(1.0) } }
```

```rust
// widget/state.rs
use crate::geometry::*;

/// Opaque, platform-defined window token (Windows: HWND as u64). Never persisted as a live reference.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WindowToken(pub u64);

/// What a LIVE widget mirrors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LiveSource {
    /// Mirrors whatever is visible on screen inside `rect` (monitor-agnostic physical coords).
    /// Occluding windows WILL appear in the widget (documented behavior).
    ScreenRegion { monitor: MonitorId, rect: ScreenRect },
    /// Mirrors a specific top-level window even when covered by other windows.
    /// `crop` is relative to the window's visible frame origin (DWMWA_EXTENDED_FRAME_BOUNDS).
    /// `fallback_region` is used if the window handle is gone after an app restart / on Win10.
    Window {
        window: WindowToken,
        crop: ScreenRect,
        title_hint: String,
        fallback_region: ScreenRect,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WidgetMode {
    /// Frozen image taken at selection time. No capture stream is held.
    Snapshot,
    /// Continuously updated from `source`.
    Live(LiveSource),
}

/// Input behavior of the widget window.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Interaction {
    /// Drag to move, edge/corner resize, wheel = opacity, Ctrl+wheel = scale, context menu.
    Normal,
    /// Fixed position/size; wheel + context menu still work (no drag, no resize).
    Locked,
    /// Fully click-through (WS_EX_TRANSPARENT). Reachable only via tray menu or the toggle hotkey.
    ClickThrough,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SourceHealth {
    Ok,
    PausedByUser,
    SourceMinimized,                 // window-bound only: keeps last frame
    SourceClosed,                    // window-bound only: keeps last frame, dimmed
    CaptureLost { reason: String },  // DXGI ACCESS_LOST / secure desktop; auto-retrying
    Unsupported { reason: String },  // e.g. DRM-protected surface suspected (all-black frames)
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefreshRate {
    Manual,          // refresh only on user command (context menu / hotkey)
    Fps(u8),         // 1..=60
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WidgetState {
    pub id: WidgetId,
    pub title: String,                 // shown in tray/settings list; default "Widget 3"
    pub mode: WidgetMode,
    /// On-screen window rect (physical px, virtual-desktop coords). This is the single source of truth for pos/size.
    pub frame: ScreenRect,
    /// Pixel size of the captured source region (never changes after creation; crop updates replace it).
    pub source_size: PhysSize,
    /// Derived: frame.w / source_size.w. Stored only for persistence readability; recomputed on load.
    pub scale: f32,
    pub opacity: Opacity,
    pub always_on_top: bool,
    pub interaction: Interaction,
    pub lock_aspect: bool,
    pub refresh: RefreshRate,
    pub visible: bool,                 // hidden via "hide all"
    pub health: SourceHealth,
    pub created_at_unix_ms: u64,
}

impl WidgetState {
    /// New widget placed exactly over the selection (pixel-perfect "pin in place"). (M1)
    pub fn from_selection(id: WidgetId, rect: ScreenRect, mode: WidgetMode, defaults: &crate::config::WidgetDefaults, now_ms: u64) -> Self;
    pub fn recompute_scale(&mut self);   // scale = frame.w / source_size.w                        (M1)
    pub fn is_live(&self) -> bool;       //                                                          (M1)
}
```

```rust
// widget/hit_test.rs  — PURE; platform maps HitZone → HTxxx codes
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HitZone {
    Body,                       // drag-move (HTCAPTION)
    Left, Right, Top, Bottom,
    TopLeft, TopRight, BottomLeft, BottomRight,
    Locked,                     // HTCLIENT: no drag, no resize
    Passthrough,                // HTTRANSPARENT (only meaningful with WS_EX_TRANSPARENT)
}

#[derive(Copy, Clone, Debug)]
pub struct HitMetrics { pub edge_px: u32, pub corner_px: u32 }  // physical px = DIP * dpi/96 (e.g. 6 & 14 DIP)

/// `p` is CLIENT-local physical px (0,0 = top-left of widget). Corner zones win over edge zones.
/// Windows smaller than 3*corner_px in either axis disable corner zones on that axis (prevents un-grabbable body).
pub fn hit_test(size: PhysSize, p: PhysPoint, m: HitMetrics, i: Interaction) -> HitZone;   // (M1)
```

```rust
// widget/geometry.rs — aspect-lock & scale math (pure)
pub enum ResizeEdge { Left, Right, Top, Bottom, TopLeft, TopRight, BottomLeft, BottomRight }
/// Given the proposed rect from WM_SIZING and the drag edge, return a rect that keeps `aspect` (w/h),
/// anchoring the edge/corner opposite to the drag. Enforces MIN_WIDGET_SIDE.                   (M1)
pub fn constrain_aspect(proposed: ScreenRect, edge: ResizeEdge, aspect: f32) -> ScreenRect;
/// Ctrl+wheel zoom: scale around the window center, clamp to [0.1x, 8x] of source_size.         (M1)
pub fn scaled_frame(current: ScreenRect, source: PhysSize, notches: i32, step: f32) -> ScreenRect;
pub const MIN_WIDGET_SIDE: u32 = 32;
```

```rust
// widget/registry.rs
pub struct WidgetRegistry { /* HashMap<WidgetId, WidgetState>, Vec<WidgetId> z-order */ }
impl WidgetRegistry {
    pub fn insert(&mut self, w: WidgetState);
    pub fn get(&self, id: WidgetId) -> Option<&WidgetState>;
    pub fn get_mut(&mut self, id: WidgetId) -> Option<&mut WidgetState>;
    pub fn remove(&mut self, id: WidgetId) -> Option<WidgetState>;
    pub fn iter(&self) -> impl Iterator<Item = &WidgetState>;
    pub fn len(&self) -> usize;
    pub fn live_count(&self) -> usize;
}                                                              // (M1)
```

## 3.3 Configuration (`pinlet-core/src/config`)

```rust
// config/model.rs
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub schema_version: u32,          // = CURRENT_SCHEMA (1)
    pub general: GeneralConfig,
    pub hotkeys: HotkeyConfig,
    pub widget: WidgetDefaults,
    pub capture: CaptureConfig,
    pub export: ExportConfig,
    pub appearance: AppearanceConfig,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub autostart: bool,              // default false
    pub show_splash: bool,            // default true (ignored when launched with --autostart)
    pub splash_duration_ms: u32,      // default 1300, clamped 800..=1500
    pub restore_widgets_on_start: bool, // default false
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    pub begin_selection: HotkeySpec,          // default Ctrl+Alt+P
    pub toggle_click_through_all: HotkeySpec, // default Ctrl+Alt+L
    pub toggle_visibility_all: HotkeySpec,    // default Ctrl+Alt+H
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetDefaults {
    pub default_mode: DefaultWidgetMode,      // Live | Snapshot ; default Live
    pub default_opacity: Opacity,             // default 1.0
    pub wheel_opacity_step: f32,              // default 0.05, clamped 0.01..=0.25
    pub always_on_top: bool,                  // default true
    pub lock_aspect: bool,                    // default true
    pub live_refresh: RefreshRate,            // default Fps(10)
    pub on_source_closed: SourceClosedPolicy, // Keep | CloseWidget ; default Keep
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureConfig {
    pub backend: CaptureBackendPref,   // Auto | DesktopDuplication | GdiPolling ; default Auto
    pub prefer_window_capture: bool,   // default true (used only when platform reports borderless WGC)
    pub show_cursor: bool,             // default false
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportConfig {
    pub save_dir: Option<std::path::PathBuf>, // None ⇒ <Pictures>\Pinlet
    pub format: ImageFormat,                  // Png | Jpeg ; default Png
    pub jpeg_quality: u8,                     // default 90, clamped 50..=100
    pub also_copy_when_saving: bool,          // default false
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme: ThemePref,              // System | Light | Dark ; default System
    pub accent_hex: String,            // default "#4C8DFF"
    pub reduce_motion: ReduceMotion,   // System | Always | Never ; default System
}

pub const CURRENT_SCHEMA: u32 = 1;
impl Default for AppConfig { /* every default above, in config/defaults.rs */ }
impl AppConfig { pub fn validated(self) -> Self; }   // clamps/repairs; never fails                          (M1)
```

```rust
// config/store.rs
pub struct ConfigStore { path: std::path::PathBuf }
impl ConfigStore {
    pub fn new(path: std::path::PathBuf) -> Self;
    /// Missing file ⇒ defaults (and writes them). Parse error ⇒ rename bad file to config.toml.bad-<unix>, return defaults, report ConfigError via Result::Ok((cfg, Some(warning))).
    pub fn load(&self) -> Result<(AppConfig, Option<ConfigWarning>), ConfigError>;
    /// Atomic: write `config.toml.tmp` in same dir → fsync → std::fs::rename over target.
    pub fn save(&self, cfg: &AppConfig) -> Result<(), ConfigError>;
}                                                                                                               // (M1)
```

**Reference `config.toml` (default output; `docs/config-reference.md` documents every key):**

```toml
schema_version = 1

[general]
autostart = false
show_splash = true
splash_duration_ms = 1300
restore_widgets_on_start = false

[hotkeys]
begin_selection = "Ctrl+Alt+P"
toggle_click_through_all = "Ctrl+Alt+L"
toggle_visibility_all = "Ctrl+Alt+H"

[widget]
default_mode = "live"            # "live" | "snapshot"
default_opacity = 1.0            # 0.20 .. 1.00
wheel_opacity_step = 0.05
always_on_top = true
lock_aspect = true
live_refresh = { fps = 10 }      # or "manual"
on_source_closed = "keep"        # "keep" | "close"

[capture]
backend = "auto"                 # "auto" | "desktop_duplication" | "gdi_polling"
prefer_window_capture = true
show_cursor = false

[export]
# save_dir = "C:\\Users\\you\\Pictures\\Pinlet"   # omitted ⇒ default
format = "png"                   # "png" | "jpeg"
jpeg_quality = 90
also_copy_when_saving = false

[appearance]
theme = "system"
accent_hex = "#4C8DFF"
reduce_motion = "system"
```

**File locations:** config → `%APPDATA%\Pinlet\config.toml`; widget state → `%APPDATA%\Pinlet\state.json`; snapshot cache → `%LOCALAPPDATA%\Pinlet\cache\snapshots\<id>.png`; logs → `%LOCALAPPDATA%\Pinlet\logs\`. Portable mode: if `pinlet.portable` exists beside the exe, all of the above live in `.\data\`.

## 3.4 Hotkeys (`pinlet-core/src/hotkey`)

```rust
bitflags::bitflags! {
    #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
    pub struct Modifiers: u8 { const CTRL = 1; const ALT = 2; const SHIFT = 4; const WIN = 8; }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum NamedKey { Space, Tab, Enter, Escape, Backspace, Insert, Delete, Home, End, PageUp, PageDown,
                    Up, Down, Left, Right, PrintScreen }

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key { Char(char /* 'A'..='Z' | '0'..='9' */), F(u8 /* 1..=24 */), Named(NamedKey) }

/// Serialized as a string such as "Ctrl+Alt+P" (custom Serialize/Deserialize via Display/FromStr).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct HotkeySpec { pub modifiers: Modifiers, pub key: Key }

impl std::str::FromStr for HotkeySpec { type Err = HotkeyParseError; /* case-insensitive, any order, "Win"/"Meta" accepted */ }
impl std::fmt::Display for HotkeySpec { /* canonical order: Ctrl+Alt+Shift+Win+Key */ }
impl HotkeySpec {
    /// A hotkey must have ≥1 of Ctrl/Alt/Win (Shift alone or bare keys are rejected, except F-keys).  (M1)
    pub fn is_valid_global(&self) -> bool;
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyAction { BeginSelection, ToggleClickThroughAll, ToggleVisibilityAll }
```

## 3.5 Controller events & commands (`pinlet-core/src/controller`)

```rust
// controller/event.rs — everything that can happen. Produced by platform code, consumed by AppController.
pub enum AppEvent {
    Boot { autostart_launch: bool, no_splash_flag: bool },
    SplashFinished,
    Hotkey(HotkeyAction),
    HotkeyRegistrationFailed { action: HotkeyAction, spec: HotkeySpec, reason: HotkeyError },
    Tray(TrayCommand),
    Selection(SelectionOutcome),                    // from overlay
    Widget { id: WidgetId, event: WidgetEvent },    // from widget windows
    Stream { id: WidgetId, status: StreamStatus },  // from capture
    DisplaysChanged(VirtualDesktop),
    SettingsChanged(Box<AppConfig>),                // full new config from settings UI
    SettingsClosed,
    ExportFinished { request_id: u64, result: Result<ExportOutcome, String> },
    SecondInstanceLaunched,                         // opens Settings
    QuitRequested,
}

pub enum SelectionOutcome {
    Completed { monitor: MonitorId, rect: ScreenRect, modifiers: Modifiers, window_hint: Option<WindowHint> },
    Cancelled,
    Failed(String),
}
pub struct WindowHint { pub window: WindowToken, pub frame: ScreenRect, pub title: String }

pub enum WidgetEvent {
    Moved(ScreenRect), Resized(ScreenRect),
    OpacityWheel { notches: i32 }, ScaleWheel { notches: i32 },
    ContextAction(WidgetAction),
    CloseRequested,
}
pub enum WidgetAction {
    TogglePause, RefreshNow, ToggleMode /* live⇄snapshot */, ToggleAlwaysOnTop,
    SetInteraction(Interaction), ResetScale, CopyToClipboard, SaveToFile, Close,
    SetOpacityPercent(u8), // applies an absolute percentage through Opacity
}

pub enum TrayCommand {
    PinRegion, OpenSettings, ToggleAllVisible, ToggleAllClickThrough, CloseAllWidgets,
    ToggleAutostart, ShowWidget(WidgetId), CloseWidget(WidgetId), About, Quit,
}

pub enum StreamStatus { Started, Frame, Stalled, Recovering { reason: String }, Recovered, SourceMinimized,
                        SourceRestored, SourceClosed, Fatal { reason: String } }
```

```rust
// controller/command.rs — everything the app asks the platform to do. Produced by the reducer; executed by pinlet-app::executor.
pub enum AppCommand {
    RegisterHotkeys(HotkeyConfig),
    PlayTrayReady,
    ShowSplash { duration_ms: u32, reduce_motion: bool },
    DismissSplash,
    BeginSelection(SelectionRequest),
    CancelSelection,
    CreateWidget { state: WidgetState, initial_frame_from_selection: bool },
    ApplyWidgetPatch { id: WidgetId, patch: WidgetPatch },
    DestroyWidget(WidgetId),
    StartStream { id: WidgetId, request: StreamRequest },
    UpdateStream { id: WidgetId, max_fps: Option<u8>, paused: Option<bool> },
    StopStream(WidgetId),
    RefreshWidgetNow(WidgetId),
    Export(ExportRequest),
    OpenSettings { config: Box<AppConfig>, widgets: Vec<WidgetState> },
    UpdateSettingsWidgets(Vec<WidgetState>),
    CloseSettings,
    SetAutostart(bool),
    PersistConfig(Box<AppConfig>),          // debounced by the executor (500 ms)
    PersistWidgets(Vec<WidgetState>),       // debounced; snapshot PNGs written once on creation
    UpdateTray(TrayMenuModel),
    Toast(ToastKind, String),               // tray balloon (NIF_INFO) — used sparingly
    Quit,
}

pub struct ExportRequest {
    pub request_id: u64,
    pub source: ExportSource,               // Selection(rect,monitor) | Widget(WidgetId)
    pub target: ExportTarget,               // Clipboard | File { dir, format, jpeg_quality }
}
```

## 3.6 Platform HAL traits (`pinlet-platform`)

```rust
// events.rs
/// Thread-safe; implemented by the app. Capture threads & others call this to inject events into the UI thread.
pub trait EventSink: Send + Sync + 'static { fn send(&self, ev: AppEvent); }
/// Wakes the UI thread's message loop (Windows: PostMessageW(hidden_hwnd, WM_APP_WAKE)).
pub trait UiWaker: Send + Sync + 'static { fn wake(&self); }

// capabilities.rs
#[derive(Clone, Debug, Default)]
pub struct PlatformCapabilities {
    pub os_name: String, pub os_build: u32,
    pub window_bound_capture: bool,          // WGC available AND borderless acquired
    pub exclude_self_from_capture: bool,     // WDA_EXCLUDEFROMCAPTURE honored
    pub system_backdrop_blur: bool,          // Win11 22H2+
    pub rounded_window_corners: bool,
    pub max_capture_fps: u8,
}
```

```rust
// capture.rs
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct StreamId(pub u64);              // == WidgetId.0 for widget streams

#[derive(Clone, Debug)]
pub enum CaptureSource {
    ScreenRegion { monitor: MonitorId, rect: ScreenRect },
    Window { window: WindowToken, crop: ScreenRect },
}

#[derive(Clone, Debug)]
pub struct StreamRequest { pub id: StreamId, pub source: CaptureSource, pub max_fps: u8 /*0 = manual*/, pub include_cursor: bool }

#[derive(thiserror::Error, Debug, Clone)]
pub enum CaptureError {
    #[error("capture access lost ({0}); will retry")] AccessLost(String),
    #[error("capture not supported here: {0}")]       Unsupported(String),
    #[error("device removed")]                        DeviceRemoved,
    #[error("invalid region")]                        InvalidRegion,
    #[error("platform error: {0}")]                   Platform(String),
}

/// Frames never cross the HAL as pixels (they stay GPU-resident inside the platform crate).
/// The widget renderer pulls the latest texture itself. This keeps the hot path allocation-free.
pub trait CaptureStream: Send {
    fn id(&self) -> StreamId;
    fn set_max_fps(&mut self, fps: u8);
    fn set_paused(&mut self, paused: bool);
    fn request_refresh(&mut self);                         // forces one fresh frame even if Manual/paused
    fn update_source(&mut self, source: CaptureSource) -> Result<(), CaptureError>;
    fn stop(self: Box<Self>);                              // idempotent; joins/releases resources
}

pub trait ScreenCapturer {
    fn capabilities(&self) -> PlatformCapabilities;
    fn enumerate_monitors(&self) -> Result<VirtualDesktop, CaptureError>;
    /// Freeze-frame for the selection overlay: one full image per monitor, taken as close together as possible.
    fn capture_all_monitors_once(&self) -> Result<Vec<(MonitorId, CpuImage)>, CaptureError>;
    /// Single-shot crop of the live screen (used by snapshot export of a live widget & selection export).
    fn capture_region_once(&self, monitor: MonitorId, rect: ScreenRect) -> Result<CpuImage, CaptureError>;
    /// Starts a live stream whose frames will be delivered to the widget renderer (same process).
    fn start_stream(&self, req: StreamRequest, sink: std::sync::Arc<dyn EventSink>) -> Result<Box<dyn CaptureStream>, CaptureError>;
}
```

```rust
// hotkey.rs
#[derive(thiserror::Error, Debug, Clone, PartialEq, Eq)]
pub enum HotkeyError {
    #[error("hotkey is already in use by another application")] Conflict,
    #[error("invalid hotkey: {0}")]                              Invalid(String),
    #[error("platform error: {0}")]                              Platform(String),
}

/// Not `Send`: Windows ties RegisterHotKey to the registering thread (the UI thread).
pub trait GlobalHotkeyManager {
    fn register(&mut self, action: HotkeyAction, spec: HotkeySpec) -> Result<(), HotkeyError>;
    fn unregister(&mut self, action: HotkeyAction);
    fn unregister_all(&mut self);
    /// Conflict probe: tries to register and immediately unregisters a spec. Used by the settings hotkey-capture control.
    fn probe(&mut self, spec: HotkeySpec) -> Result<(), HotkeyError>;
    /// Temporary, selection-scoped key (Esc) so cancel works even if the overlay fails to get focus.
    fn register_temporary_escape(&mut self) -> Result<(), HotkeyError>;
    fn unregister_temporary_escape(&mut self);
    // Dispatch: implementation posts AppEvent::Hotkey(action) via the EventSink given at construction.
}
```

```rust
// overlay.rs
pub struct SelectionRequest {
    pub desktop: VirtualDesktop,
    pub frozen: Vec<(MonitorId, CpuImage)>,        // freeze-frames (moved into the overlay; dropped on close)
    pub windows: Vec<WindowHint>,                  // z-ordered candidate windows snapshot (top first)
    pub accent: [u8; 3],
    pub min_selection_px: u32,                     // default 8
}

pub struct WidgetWindowSpec {
    pub state: WidgetState,
    pub initial_image: Option<CpuImage>,           // crop from freeze-frame so no blank flash (None for restore)
    pub wheel_opacity_step: f32,
}

#[derive(Default, Clone)]
pub struct WidgetPatch {
    pub frame: Option<ScreenRect>,
    pub opacity: Option<Opacity>,
    pub always_on_top: Option<bool>,
    pub interaction: Option<Interaction>,
    pub visible: Option<bool>,
    pub health: Option<SourceHealth>,
    pub title: Option<String>,
    pub lock_aspect: Option<bool>,
    pub mode_snapshot_freeze: bool,                // keep last texture, drop live updates
}

#[derive(thiserror::Error, Debug)]
pub enum OverlayError {
    #[error("gpu device unavailable: {0}")] Gpu(String),
    #[error("window creation failed: {0}")] Window(String),
    #[error("selection already active")]   Busy,
}

/// All methods are UI-thread only. Results come back via EventSink (AppEvent::Selection / AppEvent::Widget).
pub trait WindowOverlayEngine {
    fn begin_selection(&mut self, req: SelectionRequest) -> Result<(), OverlayError>;
    fn cancel_selection(&mut self);
    fn create_widget(&mut self, spec: WidgetWindowSpec) -> Result<(), OverlayError>;
    fn apply_patch(&mut self, id: WidgetId, patch: WidgetPatch);
    fn destroy_widget(&mut self, id: WidgetId);
    fn read_widget_image(&mut self, id: WidgetId) -> Result<CpuImage, OverlayError>;  // GPU readback for export
    fn widget_ids(&self) -> Vec<WidgetId>;
    /// Edge/corner/drag hit-testing is delegated to `pinlet_core::widget::hit_test`; the engine only
    /// supplies DPI-scaled `HitMetrics` and maps `HitZone` → native codes (HTLEFT … HTCAPTION).
}
```

```rust
// tray.rs
pub struct TrayMenuModel {
    pub begin_selection_hotkey_label: String,
    pub widgets: Vec<(WidgetId, String, bool /*visible*/)>,
    pub autostart: bool,
    pub all_visible: bool,
}
pub trait TrayService {
    fn install(&mut self, model: &TrayMenuModel) -> Result<(), String>;
    fn update(&mut self, model: &TrayMenuModel);
    fn toast(&mut self, kind: ToastKind, text: &str);
    fn remove(&mut self);
    // Dispatch: AppEvent::Tray(TrayCommand) via EventSink; re-installs itself on Explorer restart.
}

// clipboard.rs
pub trait ClipboardService { fn set_image(&mut self, img: &CpuImage) -> Result<(), String>; }

// autostart.rs
pub trait AutostartService { fn is_enabled(&self) -> bool; fn set_enabled(&mut self, on: bool) -> Result<(), String>; }

// paths.rs
pub struct PlatformPaths { pub config_dir: PathBuf, pub cache_dir: PathBuf, pub log_dir: PathBuf, pub default_save_dir: PathBuf, pub exe_path: PathBuf }

// ui_host.rs
pub trait UiHost {
    /// Creates the splash window, plays it, destroys it, then emits AppEvent::SplashFinished. Skippable by click/Esc.
    fn show_splash(&mut self, duration_ms: u32, reduce_motion: bool, accent: [u8; 3]);
    fn dismiss_splash(&mut self);
    /// Create-or-focus. Drops ALL UI resources on close and emits AppEvent::SettingsClosed.
    fn open_settings(&mut self, config: AppConfig, widgets: Vec<WidgetState>);
    fn update_settings_widgets(&mut self, widgets: Vec<WidgetState>);
    fn close_settings(&mut self);
    fn is_settings_open(&self) -> bool;
}

// lib.rs
pub struct Platform {
    pub capabilities: PlatformCapabilities,
    pub capturer: Box<dyn ScreenCapturer>,
    pub hotkeys: Box<dyn GlobalHotkeyManager>,
    pub overlay: Box<dyn WindowOverlayEngine>,
    pub tray: Box<dyn TrayService>,
    pub clipboard: Box<dyn ClipboardService>,
    pub autostart: Box<dyn AutostartService>,
    pub ui: Box<dyn UiHost>,
    pub paths: PlatformPaths,
    pub desktop: VirtualDesktop,
}
/// Runs the native event loop on the calling (main) thread until Quit. Calls `on_event` for every AppEvent.
pub trait PlatformRuntime {
    fn run(self: Box<Self>, handler: Box<dyn FnMut(AppEvent, &mut Platform)>) -> i32;
}
```

## 3.7 `Painter` — the portable drawing contract (`pinlet-ui/src/painter.rs`)

```rust
#[derive(Copy, Clone, Debug, PartialEq)] pub struct Color { pub r: f32, pub g: f32, pub b: f32, pub a: f32 } // straight alpha, sRGB
#[derive(Copy, Clone, Debug, PartialEq)] pub struct RectF { pub x: f32, pub y: f32, pub w: f32, pub h: f32 } // DIPs
#[derive(Copy, Clone, Debug, PartialEq)] pub struct PointF { pub x: f32, pub y: f32 }

#[derive(Clone, Debug)]
pub enum Brush { Solid(Color), LinearGradient { from: PointF, to: PointF, stops: Vec<(f32, Color)> },
                 RadialGradient { center: PointF, radius: f32, stops: Vec<(f32, Color)> } }

#[derive(Clone, Debug)]
pub struct TextStyle { pub size_dip: f32, pub weight: u16 /*400,600*/, pub color: Color, pub align: TextAlign, pub wrap: bool }
#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub enum TextAlign { Left, Center, Right }

/// Implemented by `D2dPainter` (Windows). All coordinates in DIPs; the backend applies dpi scaling.
pub trait Painter {
    fn clear(&mut self, color: Color);                                     // transparent clear = Color{a:0.0,..}
    fn fill_rect(&mut self, r: RectF, brush: &Brush);
    fn fill_rounded_rect(&mut self, r: RectF, radius: f32, brush: &Brush);
    fn stroke_rounded_rect(&mut self, r: RectF, radius: f32, width: f32, brush: &Brush);
    fn stroke_line(&mut self, a: PointF, b: PointF, width: f32, brush: &Brush);
    fn fill_ellipse(&mut self, center: PointF, rx: f32, ry: f32, brush: &Brush);
    fn draw_text(&mut self, text: &str, r: RectF, style: &TextStyle);
    fn measure_text(&mut self, text: &str, max_width: f32, style: &TextStyle) -> (f32, f32);
    fn push_clip_rounded(&mut self, r: RectF, radius: f32);
    fn pop_clip(&mut self);
    fn push_opacity(&mut self, alpha: f32);  fn pop_opacity(&mut self);
    fn dpi_scale(&self) -> f32;
}
```

```rust
// pinlet-ui/src/splash/script.rs  — deterministic, unit-testable, no OS
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SplashFrame {
    pub reticle: RectF, pub reticle_alpha: f32, pub bracket_len: f32,
    pub card: RectF,    pub card_alpha: f32,    pub glow: f32 /*0..1*/,
    pub text_alpha: f32, pub text_offset_y: f32, pub window_alpha: f32,
}
pub struct SplashTimeline { pub total_ms: u32, pub reduce_motion: bool }
impl SplashTimeline {
    pub fn sample(&self, t_ms: u32) -> SplashFrame;                          // (M6) see §4.4 for keyframes
    pub fn is_finished(&self, t_ms: u32) -> bool;
    pub fn skip_fade_out(&self, t_at_skip_ms: u32, t_now_ms: u32) -> Option<f32>; // 120 ms fade; None when done
}
pub fn draw_splash(p: &mut dyn Painter, f: &SplashFrame, accent: Color, theme: &Theme); // (M6)
```

```rust
// pinlet-ui/src/settings/mod.rs
pub enum SettingsChange { Config(AppConfig), WidgetAction(WidgetId, WidgetAction), CloseAllWidgets, ProbeHotkey(HotkeySpec), PickSaveDir }
pub struct SettingsUi { /* private */ }
impl SettingsUi {
    pub fn new(config: AppConfig, widgets: Vec<WidgetState>, theme: Theme, caps: &PlatformCapabilities) -> Self;
    pub fn set_widgets(&mut self, widgets: Vec<WidgetState>);
    pub fn set_hotkey_probe_result(&mut self, spec: HotkeySpec, ok: Result<(), HotkeyError>);
    pub fn set_save_dir(&mut self, dir: PathBuf);
    pub fn handle_input(&mut self, input: UiInput, size_dip: (f32, f32)) -> UiResponse; // { redraw: bool, cursor: UiCursor }
    pub fn paint(&mut self, p: &mut dyn Painter, size_dip: (f32, f32));
    pub fn take_changes(&mut self) -> Vec<SettingsChange>;
}
```

## 3.8 Error taxonomy

| Crate | Type | Rule |
|---|---|---|
| core | `CoreError`, `ConfigError`, `ExportError` (`thiserror`) | Never panic on user data; `validated()` repairs instead of failing. |
| platform | `CaptureError`, `HotkeyError`, `OverlayError` | Cross-HAL errors are small enums with `String` payloads (no `windows::core::Error` leakage). |
| platform-windows | internal `WinError(windows::core::Error)` mapped at the trait boundary | `HRESULT` kept in the string for logs. |
| app | `anyhow::Error` | Only for `main`/bootstrap. |

**Failure policy:** any failure in a *secondary* feature (tray toast, autostart write, config save) is logged and surfaced as a non-modal tray toast at most once per cause; it must never terminate the process. `panic = "abort"` plus a panic hook that writes the message and backtrace to the log first.

---

# Chapter 4 — Windows Low-Level Core Mechanisms and Key Difficulty Resolution

**Global Windows invariants (required in every Win32 file):**

- `#![deny(unsafe_op_in_unsafe_fn)]`; every raw handle is wrapped in an RAII type from `win_util/raii.rs`; no `unsafe` outside `pinlet-platform-windows`.
- **`lParam` coordinates are signed:** use `GET_X_LPARAM`/`GET_Y_LPARAM` (`(lp & 0xFFFF) as i16 as i32`). Never `LOWORD`/`HIWORD` as `u16` for screen/mouse positions — this is the #1 bug with secondary monitors at negative coordinates.
- All windows are created on the UI thread. Window procedures recover `&mut State` from `GWLP_USERDATA` through the trampoline in `win_util/wndclass.rs`; re-entrancy guarded with a `RefCell` + `try_borrow_mut` (drop the message if already borrowed rather than panic).
- Custom messages: `WM_APP_WAKE = WM_APP+1`, `WM_APP_TRAY = WM_APP+2`, `WM_APP_FRAME = WM_APP+3` (wParam = widget id), `WM_APP_SECOND_INSTANCE = WM_APP+4`.
- Minimum OS gate at startup (`os_version.rs`, `RtlGetVersion`): build ≥ **19041**. Otherwise show a `MessageBoxW` and exit.

---

## 4.1 High-DPI awareness and multi-monitor coordinate mapping

### 4.1.1 Process awareness
1. The **manifest** declares `PerMonitorV2` (authoritative).
2. Defensive runtime call as the first statement of `main` (ignored if the manifest already set it): `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)`.
3. Under PMv2 every Win32 geometry API (`GetCursorPos`, `GetWindowRect`, `SetWindowPos`, `MONITORINFO.rcMonitor`, `DXGI_OUTPUT_DESC.DesktopCoordinates`) uses **physical pixels** in the virtual-desktop space. This is why the whole codebase uses physical px (Chapter 3 invariant) — **no conversion is ever applied to model data.**

### 4.1.2 Monitor enumeration (`monitors.rs`)
- `EnumDisplayMonitors(None, None, cb, …)` → for each `HMONITOR`: `GetMonitorInfoW` (`MONITORINFOEXW`: `rcMonitor`, `rcWork`, `dwFlags & MONITORINFOF_PRIMARY`, `szDevice`), `GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &dx, &dy)` (use `dx`), refresh rate via `EnumDisplaySettingsW(szDevice, ENUM_CURRENT_SETTINGS)`.
- Build `VirtualDesktop`, sorted by `(bounds.y, bounds.x)` for determinism.
- Re-enumerate on `WM_DISPLAYCHANGE`, `WM_DPICHANGED` (any window), and `WM_SETTINGCHANGE`; compare to the cached value; if different send `AppEvent::DisplaysChanged`.

### 4.1.3 Mixed scaling (e.g. 100 % primary + 150 % secondary)
- **Selection:** each overlay window is sized to its monitor's *physical* rect. The HUD/crosshair/handle sizes are drawn in DIPs using the **overlay's own monitor DPI** (`ID2D1DeviceContext::SetDpi(dpi, dpi)`), so text is crisp and equally sized in *millimetres* on both screens. The numbers shown in the HUD are physical pixels (it is a pixel-accurate capture tool).
- **Pin-in-place:** the widget window is created with `x,y,w,h` = the selection rect (physical). Because the *position* determines which monitor's DPI the window gets at creation, create it directly at the target rect with `CreateWindowExW(...)` and immediately call `SetWindowPos(hwnd, …, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER)` once more, then verify `GetWindowRect == requested`; if not (rounding by the OS), re-apply once and log a warning.
- **`WM_DPICHANGED` on widgets:** *ignore the suggested rect* (`lParam` RECT). A widget represents pixels; when dragged to a monitor with a different scale it keeps its physical size (users can Ctrl+wheel to rescale). Only update the cached DPI used for hit-test thickness and border drawing, and call `GetDpiForWindow` to refresh. Return 0.
- **Settings window:** *do* honor `WM_DPICHANGED` (apply suggested rect) because it's a normal UI window; the UI kit works in DIPs and re-lays out.
- **Fractional scales (125 %, 175 %):** hit-test thickness = `round(DIP × dpi / 96)`, min 3 px. Never use integer `scale` math.

### 4.1.4 Negative coordinates (secondary monitor left of / above primary)
- All geometry is `i32`; `ScreenRect.w/h` are `u32`; `right()/bottom()` return `i64` to avoid overflow. Use `to_local(monitor.bounds.origin())` to obtain monitor-local coordinates (always ≥ 0) for freeze-frame cropping and DXGI duplication (duplication frames are in the *output's own* pixel space with origin (0,0)).
- Mouse position: `GetCursorPos` (physical, signed). Mouse messages inside an overlay window give client coordinates; convert with `client + overlay_monitor.bounds.origin()`. In `WM_NCHITTEST` the `lParam` is **screen** coordinates → `GET_X_LPARAM` signed → subtract `GetWindowRect().left/top` for client-local.
- **Rotation:** `DXGI_OUTPUT_DESC.Rotation` ≠ `IDENTITY` (portrait monitors): duplication frames come in the *unrotated* orientation. v1 rule: if rotation ≠ 0, use the **GDI BitBlt backend** for that monitor (documented limitation) — rotating on the GPU is deferred to v1.1. (Selection freeze-frame also uses GDI on such monitors.)
- **Display topology change while widgets exist:** on `DisplaysChanged`, for each widget call `VirtualDesktop::clamp_rect_visible`; for `ScreenRegion` live sources whose `MonitorId` vanished, remap by `monitor_for_rect(rect)`; restart affected streams.

### 4.1.5 Required DPI test matrix (`docs/testing-windows.md`)
(a) 100 % single; (b) 100 % + 150 % with secondary on the **right**; (c) secondary on the **left** (x < 0); (d) secondary **above** (y < 0); (e) 125 % + 175 %; (f) secondary rotated 90°; (g) change scale live in Settings while a widget is pinned; (h) unplug the secondary while a widget lives on it. For each: pin a region that straddles nothing (selection is single-monitor), verify the widget appears *pixel-aligned* over the source (flicker-compare by toggling visibility).

---

## 4.2 Global hotkey registration and region-selection overlay

### 4.2.1 Hotkey plumbing
- **Hidden message-only window** (`HWND_MESSAGE` parent, class `PinletHiddenWnd`) created on the UI thread (`runtime/hidden_window.rs`). It owns hotkeys, tray callbacks, `TaskbarCreated`, `WM_DISPLAYCHANGE`, `WM_SETTINGCHANGE`, `WM_POWERBROADCAST`, `WM_APP_WAKE`.
- Registration: `RegisterHotKey(hwnd, id, MOD_NOREPEAT | mods, vk)` with fixed ids: `1 = BeginSelection`, `2 = ToggleClickThroughAll`, `3 = ToggleVisibilityAll`, `100 = temporary Escape`.
- Mapping `Key → VK`: `Char('A'..='Z')` → `0x41..=0x5A`; `Char('0'..='9')` → `0x30..=0x39`; `F(n)` → `VK_F1 + n − 1`; named keys per Win32 `VK_*`. `Modifiers::WIN` → `MOD_WIN`.
- **Conflict detection:** `RegisterHotKey` fails with `ERROR_HOTKEY_ALREADY_REGISTERED (1409)` → `HotkeyError::Conflict`. On startup failure: still run, tray menu shows "Pin region (hotkey unavailable)", a toast says which combo failed; Settings highlights it in red. The settings capture control calls `probe()` before accepting a new combo. (Windows offers no API to enumerate others' hotkeys; attempt-and-fail is the only reliable method.)
- **Dispatch:** `WM_HOTKEY` → `wParam` id → `AppEvent::Hotkey(action)` → controller. The handler does **no work** besides sending the event.
- Re-registration: when `SettingsChanged` alters hotkeys, the executor calls `unregister_all()` then `register()` for each; on failure of the *new* combo it restores the previous one.

### 4.2.2 Selection flow (what happens on `Hotkey(BeginSelection)`)
1. Controller: state `Idle → Selecting`, emits `Command::BeginSelection` (only if not already selecting and not in `ShuttingDown`; a second press while selecting **cancels** the selection).
2. **Executor** (UI thread), in this order, target ≤ 80 ms total at 1440p ×2 monitors:
   1. `capturer.enumerate_monitors()`;
   2. `WindowCatalog::snapshot()` — `EnumWindows` (already z-ordered top→bottom) filtered by: `IsWindowVisible`, not `WS_EX_TOOLWINDOW` unless it has `WS_EX_APPWINDOW`, not **cloaked** (`DwmGetWindowAttribute(DWMWA_CLOAKED) == 0`), not minimized (`IsIconic`), not our own process, class not `Progman`/`WorkerW`/`Shell_TrayWnd` (desktop & taskbar excluded). Frame = `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)` (the *visible* rect — `GetWindowRect` includes invisible 7-px resize borders on Win10/11). Keep title via `GetWindowTextW` (≤ 128 chars);
   3. `capturer.capture_all_monitors_once()` (DXGI duplication one-shot per output; **fallback** to `BitBlt(SRCCOPY | CAPTUREBLT)` on a screen DC if `AcquireNextFrame` doesn't return within 100 ms or duplication is unavailable — e.g. RDP session, rotated output);
   4. `RegisterHotKey(Esc, id=100)` (temporary) — guarantees cancel even if the overlay never gets keyboard focus;
   5. `overlay.begin_selection(...)`.
3. **Overlay windows** (`overlay/selection_window.rs`), one per monitor:
   - Style: `WS_POPUP`; ex-style: `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP`; shown with `SW_SHOWNOACTIVATE`, then `SetForegroundWindow` (permitted because we just handled a hotkey; if it fails, fall back to the temporary Esc hotkey and mouse-only flow).
   - `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` (so the app's own duplication or other recorders never see the dim layer).
   - Rendering: DComp swap chain + D2D (§4.3.3 helper). The freeze-frame `CpuImage` is uploaded once into a D2D bitmap (`CreateBitmap`), then the CPU copy is **dropped immediately** except the crop needed for export.
   - Cursor: `WM_SETCURSOR` → `IDC_CROSS`. Pointer capture: `SetCapture` on `WM_LBUTTONDOWN`.
4. **Per-frame drawing (`selection_render.rs`), all in the overlay monitor's DIP space:**
   1. Draw frozen bitmap full-size.
   2. Fill the entire window with `rgba(0,0,0,0.45)`.
   3. If a selection exists: re-draw the **bright** (undimmed) frozen bitmap clipped to the selection rect (`PushAxisAlignedClip`) → a "cut-out" effect; stroke 1 DIP accent border; draw 8 small grip squares (visual only — v1 does not allow adjusting after release because release = pin).
   4. **Crosshair:** two 1-DIP lines (full monitor width/height) through the cursor, accent at 55 % alpha, drawn only when *not* dragging, plus while dragging thin guide ticks on the selection edges.
   5. **HUD pill** (rounded rect, 85 % black, white Segoe UI Variable 12 DIP): `"{w} × {h}  ·  ({x}, {y})"` in **physical px with virtual-desktop coordinates**; positioned 14 DIP below-right of the cursor, flipped to above/left when it would leave the monitor. A second line (60 % white, 11 DIP): `Release: pin  ·  Ctrl: copy  ·  Shift: save  ·  Esc: cancel`. Hint line shown until first drag begins, then hidden.
   6. Redraw coalescing: mouse moves set `dirty=true`; the actual `Present` occurs at most once per `WM_MOUSEMOVE` batch (drain with `PeekMessage(PM_NOREMOVE)` and only render when the queue holds no further `WM_MOUSEMOVE`).
5. **Interaction state machine inside the overlay:**
   - `WM_LBUTTONDOWN` → `DragTracker::begin(point, monitor)`; `SetCapture`.
   - `WM_MOUSEMOVE` (while captured) → `DragTracker::update(point)`; the rect is clamped to the monitor of the anchor (**decision D8**: no cross-monitor selections in v1; mouse positions outside the monitor are clamped to its edge).
   - `WM_LBUTTONUP` → `ReleaseCapture`; if `w < min_selection_px || h < min_selection_px` (default 8) → treat as an accidental click: reset selection, stay in selecting mode. Otherwise read modifier state with `GetKeyState(VK_CONTROL/VK_SHIFT)` and emit `SelectionOutcome::Completed`.
   - **Window hint:** the first `WindowHint` in z-order whose `frame.contains_rect(selection)` is attached to the outcome (used for window-bound capture on capable systems).
   - **Cancel:** `WM_RBUTTONDOWN`, `WM_KEYDOWN(VK_ESCAPE)`, temporary-Esc `WM_HOTKEY`, `WM_KILLFOCUS` *after* ≥ 300 ms of being shown (focus loss → cancel), or a second `BeginSelection` hotkey → `SelectionOutcome::Cancelled`.
6. **Teardown order (important for memory & correctness):** (a) executor *first* copies the selected crop to a `CpuImage` (for export) or hands the crop to the widget's initial texture (for pin) using the still-alive frozen bitmap; (b) destroys all overlay windows and D2D bitmaps; (c) unregisters the temporary Esc hotkey; (d) `memtrim::trim()`; (e) emits `AppEvent::Selection`.
7. **Elevated windows:** the overlay can sit above elevated apps (it is a normal topmost window of a normal-integrity process; UIPI only blocks *sending synthetic input* to higher-integrity windows). Documented limitation: if the user is on the UAC secure desktop, hotkeys do not fire.

---

## 4.3 Borderless floating widgets: interaction and live content

### 4.3.1 Window construction (`overlay/widget_window.rs`)

```
Class:      "PinletWidget"  (CS_DBLCLKS; hCursor = IDC_ARROW; hbrBackground = NULL)
Style:      WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN       // THICKFRAME is required so the system honors HTLEFT… sizing
ExStyle:    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP
            (+ WS_EX_LAYERED | WS_EX_TRANSPARENT only while Interaction::ClickThrough)
Affinity:   SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)
```
- `WM_NCCALCSIZE` (wParam = TRUE) → return 0: client area = whole window (removes the thick frame visually).
- `WM_ERASEBKGND` → return 1. No GDI painting ever.
- `WS_EX_TOOLWINDOW` keeps widgets out of the taskbar and Alt-Tab; `WS_EX_NOACTIVATE` means clicking a widget never steals focus from the user's working app.
- **Always-on-top toggle:** `SetWindowPos(hwnd, HWND_TOPMOST | HWND_NOTOPMOST, 0,0,0,0, SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE)`.
- **Rounded corners:** Win11: `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUNDSMALL`. Win10: apply an `IDCompositionRectangleClip` on the visual with corner radius 4 DIP (DComp-native; no `SetWindowRgn` jaggies). Both optional via capability flag.

### 4.3.2 Drag-move and 8-direction resize (`widget_proc.rs`)

`WM_NCHITTEST` is the whole mechanism:

```text
fn on_nchittest(lparam) -> LRESULT:
    sx = GET_X_LPARAM(lparam)  // SIGNED, screen coords
    sy = GET_Y_LPARAM(lparam)
    rc = GetWindowRect(hwnd)                       // physical
    local = PhysPoint{ x: sx - rc.left, y: sy - rc.top }
    metrics = HitMetrics{ edge_px: dip(6), corner_px: dip(14) }   // dip(n) = round(n * dpi / 96), min 3
    match pinlet_core::widget::hit_test(size, local, metrics, interaction):
        Body        → HTCAPTION          // OS runs the move loop: smooth, snaps, no custom code
        Left/Right/Top/Bottom/Corners → HTLEFT/HTRIGHT/HTTOP/HTBOTTOM/HTTOPLEFT/HTTOPRIGHT/HTBOTTOMLEFT/HTBOTTOMRIGHT
        Locked      → HTCLIENT
        Passthrough → HTTRANSPARENT
```
- Because Windows runs the *native* move/size loops, there is no hand-rolled mouse math, edge cursors are automatic, and Aero Snap / multi-monitor transitions behave naturally. (Aero Snap to screen edges is acceptable; if it proves annoying set `WS_EX_TOOLWINDOW` + handle `WM_NCLBUTTONDBLCLK` ourselves — double-click on body is intercepted to "reset to 100 % scale" so the title-bar maximize double-click never occurs.)
- **Aspect lock:** `WM_SIZING` (wParam = edge code `WMSZ_*`, lParam = `RECT*` proposed) → map to `ResizeEdge`, call `constrain_aspect`, write back the RECT, return TRUE. `Shift` held during the drag temporarily disables the lock (`GetKeyState(VK_SHIFT)`).
- **Min size:** `WM_GETMINMAXINFO` → `ptMinTrackSize = (32,32)`; `ptMaxTrackSize` = virtual desktop size.
- **Flicker-free resizing** (the fix list; every item is required):
  1. DComp + flip-model swap chain (`DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL`, `DXGI_SCALING_STRETCH`, 2 buffers, `DXGI_ALPHA_MODE_PREMULTIPLIED`) → no GDI redirection surface ⇒ no background flash.
  2. On `WM_WINDOWPOSCHANGED` (size changed) call `surface.resize(w, h)` (`ResizeBuffers`) and **render synchronously** before returning; skip if `size == last_size`.
  3. During `WM_ENTERSIZEMOVE … WM_EXITSIZEMOVE` set `interactive=true` ⇒ use `D2D1_INTERPOLATION_MODE_LINEAR`; on exit re-render once with `HIGH_QUALITY_CUBIC` if scaled < 100 % or > 100 % (at exactly 100 % use `NEAREST_NEIGHBOR` — pixel-perfect).
  4. Never call `InvalidateRect`/`WM_PAINT`; rendering is explicit (frame-driven).
- **Scale ("zoom"):** `Ctrl + wheel` → `scaled_frame()` → `SetWindowPos` (keep center). Range 10 %–800 % of source.
- **Context menu** (`WM_NCRBUTTONUP` for HTCAPTION area or `WM_CONTEXTMENU`): native `TrackPopupMenuEx(TPM_RIGHTBUTTON | TPM_NONOTIFY | TPM_RETURNCMD)` after `SetForegroundWindow(hwnd)` (+ `PostMessage(WM_NULL)` after, the documented tray/menu quirk). Items: Pause/Resume · Refresh now · Live ⇄ Snapshot · Always on top ✓ · Opacity ▸ (20/40/60/80/100 %) · Lock position · Click-through (hotkey hint) · Reset size · Copy to clipboard · Save as… · Close. (Native menus are light-themed; accepted limitation of v1.)
- **Hover chrome:** on `WM_MOUSEMOVE`/`WM_NCMOUSEMOVE` set `hover=true` + `TrackMouseEvent(TME_LEAVE | TME_NCLEAVE)`; draw a 1 px accent hairline and a tiny status badge only while hovering (and permanently if `health != Ok`). Otherwise the widget is *pure content*.

### 4.3.3 Real-time opacity via the mouse wheel
- `WM_MOUSEWHEEL`: `delta = GET_WHEEL_DELTA_WPARAM(wParam)` (signed i16); accumulate `acc += delta`; `notches = acc / WHEEL_DELTA(120)`; `acc %= 120` (supports high-resolution touchpads). Check `MK_CONTROL` in `LOWORD(wParam)` → scale instead of opacity.
- Emits `WidgetEvent::OpacityWheel{notches}` → controller → `Opacity::stepped(notches, cfg.wheel_opacity_step)` (**lower bound 0.20 enforced in the type**, so the widget can never become invisible/un-findable) → `WidgetPatch{opacity}`.
- **Implementation:** DirectComposition. `IDCompositionVisual3::SetOpacity(f32)` followed by `IDCompositionDevice::Commit()`. No re-render needed; runs on the compositor ⇒ 0 CPU/GPU cost per step. (`IDCompositionVisual3` requires Win10 1607+ — satisfied by our 2004 minimum.)
- Delivery: windows without focus receive wheel messages when the pointer is over them under the default Windows 10/11 "Scroll inactive windows" setting. If that setting is off, the hover state already known to the widget enables a fallback: nothing global is installed — document the setting in the README FAQ instead of hooking.
- Persisting: opacity changes mark `state.json` dirty; the executor debounces writes by 500 ms.
- **Click-through + opacity:** click-through widgets still honor opacity set via tray menu / settings; wheel cannot reach them by definition.
- **Click-through implementation:** toggle `WS_EX_LAYERED | WS_EX_TRANSPARENT` via `SetWindowLongPtrW(GWL_EXSTYLE)` + `SetWindowPos(SWP_FRAMECHANGED|…)`. **Spike item in M4:** verify `WS_EX_LAYERED` coexists with `WS_EX_NOREDIRECTIONBITMAP` + DComp on Win10 2004 and Win11 (it is supported on Win8+). Fallback if a platform misbehaves: keep the window without `WS_EX_LAYERED`, return `HTTRANSPARENT` from `WM_NCHITTEST` (works for same-process windows only) and *additionally* call `SetWindowRgn(hwnd, empty_region)` while click-through. Escape hatch is always the toggle hotkey and tray menu.

### 4.3.4 Local-region live refresh at low CPU/GPU cost

**Shared GPU device:** `GfxDevice` = one `ID3D11Device` created with `D3D11_CREATE_DEVICE_BGRA_SUPPORT`, `ID3D11Multithread::SetMultithreadProtected(true)`, one D2D factory of type `D2D1_FACTORY_TYPE_MULTI_THREADED`. All threads share it.

**Backend A — DXGI Desktop Duplication (default, `capture/dxgi_dup.rs`):**
- `CaptureHub` keeps `HashMap<MonitorId, DuplicatorHandle>` with a refcount. First subscriber on a monitor spawns a **named worker thread** (`pinlet-dup-<n>`); the last unsubscribing **stops it after a 2 s grace period** (avoids thrash on close+reopen).
- Worker loop (pseudo-structure, normative behavior):
  1. `IDXGIOutput1::DuplicateOutput(device)` (output matched to the `MonitorId` by `DXGI_OUTPUT_DESC.Monitor == HMONITOR`).
  2. `AcquireNextFrame(timeout_ms = time_until_next_allowed_notify or 1000)`:
     - `DXGI_ERROR_WAIT_TIMEOUT` → if `pending_notify` and interval elapsed, notify; continue.
     - Success → `GetFrameDirtyRects` + `GetFrameMoveRects`; for every subscriber whose `source_rect` intersects any dirty/move rect: `ID3D11DeviceContext::CopySubresourceRegion(sub.texture, 0, 0,0,0, desktop_image, 0, &src_box)` (GPU→GPU, widget-sized), set `sub.pending_notify = true`. Then `ReleaseFrame`.
  3. **Throttle without losing the last update:** the copy is *always* performed on intersecting dirty frames (cheap, GPU-side); only the **UI notification** is rate-limited to `1000/max_fps` ms with a *trailing edge* (the `AcquireNextFrame` timeout doubles as the trailing timer). So the widget's texture always holds the newest pixels, and a final static state is always delivered.
  4. Notification = `notify.rs`: `if !sub.frame_pending.swap(true, AcqRel) { PostMessageW(hidden_hwnd, WM_APP_FRAME, widget_id, 0) }` — coalesced; the UI thread clears `frame_pending` when it renders.
  5. When the screen is static, `AcquireNextFrame` blocks in the kernel ⇒ **0 % CPU**. When the source region isn't changing but other screen areas are, no copy happens (dirty-rect intersection test).
- **Error recovery:** `DXGI_ERROR_ACCESS_LOST` (mode switch, fullscreen exclusive app, UAC secure desktop, lock screen), `E_ACCESSDENIED` → emit `StreamStatus::Recovering`; drop the duplication; retry `DuplicateOutput` with backoff 250 ms → 500 → 1000 → 2000 (cap) ; on success emit `Recovered` and force a full copy. `DXGI_ERROR_DEVICE_REMOVED/RESET` → ask `GfxDevice::rebuild()` (UI thread), recreate all textures/streams. After 30 s of continuous failure keep retrying every 2 s but leave the widget badge on "Capture paused".
- **Cursor:** ignored by default (duplication delivers pointer separately). With `show_cursor=true`, composite the pointer shape in the widget render step if the pointer position (from `DXGI_OUTDUPL_FRAME_INFO`) lies inside the region (v1.1 stretch goal; the config key exists from day one).
- **Self-exclusion:** all Pinlet windows have `WDA_EXCLUDEFROMCAPTURE`, so a widget placed over its own source still shows the *underlying* pixels, never itself.

**Backend B — WGC window-bound (`capture/wgc_window.rs`, M7), used only when `capabilities.window_bound_capture`:**
- Availability probe (once): Windows build ≥ 22000 **and** `GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)` succeeds; then `GraphicsCaptureSession::SetIsBorderRequired(false)` per session. If either fails → capability `false` → Backend A is used for everything. *Rationale: never paint a yellow frame on the user's windows.*
- To meet the idle thread budget, request access at boot when a saved window source can rebind. In a fresh session, request it on the first selection with **Prefer window capture** enabled. [ADR 0023](adr/0023-m8-idle-performance.md)
- Per widget: `IGraphicsCaptureItemInterop::CreateForWindow(hwnd)` → `Direct3D11CaptureFramePool::CreateFreeThreaded(device, B8G8R8A8UIntNormalized, 2, size)` → `FrameArrived` runs on a thread-pool thread: copy `crop` (+ calibration offset below) with `CopySubresourceRegion` into the widget texture, then the same coalesced notify. `IsCursorCaptureEnabled(false)`. On frame-size change (`ContentSize`) call `FramePool::Recreate`.
- **Calibration (M7 spike, required):** assert `captured_size == DWMWA_EXTENDED_FRAME_BOUNDS size`; if the captured surface includes the invisible border, compute `offset = extended_frame.origin − GetWindowRect.origin` and add to `crop`. Encode the discovered rule in `window_catalog.rs` with a unit-testable pure function.
- `GraphicsCaptureItem::Closed` → `StreamStatus::SourceClosed`. Minimized window ⇒ no frames arrive; poll `IsIconic` every 500 ms on the existing 500 ms housekeeping tick of the worker → `SourceMinimized`/`SourceRestored`.
- Not captured by design: DRM/HDCP-protected surfaces (black). Detect "all-black for > 3 s on a known non-black source" only as a hint (`SourceHealth::Unsupported`) — do not over-engineer.

**Backend C — GDI polling (`capture/gdi_poll.rs`):** `BitBlt(SRCCOPY | CAPTUREBLT)` → upload via `UpdateSubresource`. Max 5 fps. Used when: duplication cannot be created (RDP, some VMs/virtual drivers), rotated outputs (v1), or `capture.backend = "gdi_polling"`.

**What the widget shows when the original region is occluded (normative):**

| Situation | Backend A/C (screen region) | Backend B (window-bound, Win11) |
|---|---|---|
| Another window covers the source | Widget shows **what is visible on screen** (the occluder). Documented; README explains the Live-Window mode. | Widget **keeps showing the real window content** (WGC renders the window regardless of occlusion). |
| Source window minimized | Shows whatever is now at that screen rect (usually desktop). | Last frame frozen + "Minimized" badge; resumes automatically on restore. |
| Source window closed | n/a (region mirror) | Last frame, dimmed 60 %, "Source closed" badge. `on_source_closed = close` closes the widget instead. |
| Source on a monitor that is disconnected | Stream → `Recovering`; widget clamped onto a visible monitor; resumes if the monitor returns. | Unaffected (window moved by OS). |
| UAC / lock screen | `CaptureLost` badge; auto-recovers. | WGC pauses; auto-recovers. |

**Widget rendering (`widget_render.rs`):** one `FrameTexture` (`DXGI_FORMAT_B8G8R8A8_UNORM`, `D3D11_USAGE_DEFAULT`, `BIND_SHADER_RESOURCE`, `MISC_SHARED` not needed) per widget. UI thread wraps it as an `ID2D1Bitmap1` (via `CreateBitmapFromDxgiSurface`) once, then each frame: `BeginDraw → DrawBitmap(dest = client rect, interpolation) → (hover border + badge) → EndDraw → Present(1, 0)`. Snapshot mode keeps the same texture but the stream is stopped (no further copies).

**Manual refresh** (`RefreshRate::Manual` or `request_refresh`): the worker is told to perform exactly one acquire+copy+notify, even if paused.

---

## 4.4 Lightweight splash animation

**Window:** class `PinletSplash`; `WS_POPUP`; ex `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP`; size **520 × 340 DIP** (scaled to the primary monitor's DPI), centered on the **monitor under the cursor** (fallback primary). Transparent background (premultiplied-alpha swap chain), no frame. `WDA_EXCLUDEFROMCAPTURE`.

**Skip rules (normative):** never shown when launched with `--autostart` or `--no-splash`, when `general.show_splash=false`, or when the OS reports "Show animations in Windows" off (`SystemParametersInfo(SPI_GETCLIENTAREAANIMATION)`) — in that last case a static 400 ms fade is used instead (the `reduce_motion` flag in `SplashTimeline`). `appearance.reduce_motion` can override.

**Non-blocking:** tray, hotkeys and config are initialized *before* the splash starts; the app is fully usable while it plays. A pressed hotkey during the splash dismisses it (fast fade) and proceeds.

**Timeline** (`SplashTimeline::sample`, `total = 1300 ms` default; all segments scale proportionally for 800–1500 ms):

| t (ms) | Segment | Easing | Detail |
|---|---|---|---|
| 0 – 150 | **Reticle appears** | `ease-out-cubic` | Four L-shaped corner brackets (2 DIP stroke, accent) at 520×300-ish rect; `reticle_alpha 0→1`; `window_alpha 0→1`. |
| 150 – 750 | **Contract** | `cubic-bezier(0.65, 0, 0.35, 1)` (ease-in-out) | Reticle rect shrinks to the card rect (320 × 200 DIP); bracket length scales 36 → 18 DIP. |
| 600 – 900 | **Card materializes + glow** | `ease-out-quart` | Rounded card (radius 16 DIP; 8 % white fill over a dark gradient, 1 DIP hairline) fades `0→1`; `glow` ramps `0→1` then settles at 0.6 (radial gradient halo + 3 concentric low-alpha rounded strokes — **no D2D effects graph**, to keep GPU memory/time minimal). |
| 780 – 1020 | **Wordmark** | `ease-out-cubic` | "Pinlet" (Segoe UI Variable Display, 28 DIP, weight 600) fades in while sliding up 8 DIP → 0. |
| 1020 – 1300 | **Hold & fade-out** | `ease-in-quad` for the last 180 ms | `window_alpha 1→0` over the final 180 ms. |

- `reduce_motion`: only `window_alpha` 0→1 (150 ms), hold, 0 (150 ms); no reticle motion.
- **Easing implementation:** `easing.rs` exposes `Easing::{Linear, EaseOutCubic, EaseInQuad, EaseOutQuart, CubicBezier(x1,y1,x2,y2)}`; `CubicBezier` uses Newton-Raphson with bisection fallback (8 iterations). All pure, unit-tested for monotonicity and endpoints (0→0, 1→1).
- **Frame loop scheduling:** the main loop (below) switches into *animating mode* while a splash exists: `MsgWaitForMultipleObjectsEx(0, null, timeout_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)` with `timeout_ms = max(1, next_frame_deadline − now)`; frame deadlines on a fixed cadence of `1000 / monitor.refresh_hz`; `Present(1, 0)` provides vsync back-pressure. Timing source: `std::time::Instant` (monotonic), **sample by elapsed time, not by frame count**, so dropped frames never lengthen the animation.
- **Skip interruption:** `WM_LBUTTONDOWN` or `WM_KEYDOWN(VK_ESCAPE)` (the window is focused with `SetForegroundWindow` after show; click-skip works regardless) → `skip_fade_out()` 120 ms fade → destroy. Any hotkey event also routes here.
- **Resource release (normative sequence):** (1) drop the D2D target bitmap and all brushes/text formats; (2) release `IDXGISwapChain1`; (3) release DComp visual → target → device; (4) `DestroyWindow`; (5) drop the `Arc<GfxDevice>` clone — if no widgets/settings remain, the D3D11 device is destroyed; (6) `memtrim::trim()`; (7) emit `AppEvent::SplashFinished`.
- **Rendering:** pure drawing code `draw_splash(&mut dyn Painter, &SplashFrame, …)` in `pinlet-ui`; no Windows code in the animation logic.

---

## 4.5 Modern lightweight settings panel and tray linkage

### 4.5.1 Tray (`tray.rs`)
- `Shell_NotifyIconW(NIM_ADD, &NOTIFYICONDATAW)` with `uID = 1`, `hWnd` = hidden window, `uCallbackMessage = WM_APP_TRAY`, `uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP`, `szTip = "Pinlet"`; then `NIM_SETVERSION` with `NOTIFYICON_VERSION_4`. (Use `uID`, not `guidItem`, so relocating the exe never invalidates the registration.)
- Icon: `LoadImageW` from the embedded resource at `GetSystemMetricsForDpi(SM_CXSMICON, dpi)`; ICO contains 16/20/24/32/48 px frames.
- **v4 callback decoding:** `LOWORD(lParam)` = event, `HIWORD(lParam)` = icon id, `wParam` = anchor point (signed `GET_X_LPARAM/GET_Y_LPARAM`). `NIN_SELECT`/`WM_LBUTTONUP` → **toggle Settings**; `WM_CONTEXTMENU` → menu at the anchor point; `WM_MBUTTONUP` → begin selection (power-user shortcut).
- **Menu:** `CreatePopupMenu`, `SetForegroundWindow(hidden)`, `TrackPopupMenuEx(TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RETURNCMD)`, then `PostMessageW(hidden, WM_NULL)`. Items:
  `Pin a region… (Ctrl+Alt+P)` · `Widgets ▸ [name: Show/Hide · Close] / Close all` · `Hide all / Show all (Ctrl+Alt+H)` · `Click-through all (Ctrl+Alt+L)` · — · `Settings…` · `Launch at login ✓` · `About Pinlet` · — · `Quit`. Command ids: base `0x1000`, widgets `0x2000 + index`.
- **Explorer restart:** `RegisterWindowMessageW("TaskbarCreated")` → re-run `NIM_ADD`.
- **Toasts:** `NIF_INFO` balloons, only for: hotkey conflict, capture-lost > 30 s, export saved ("Saved to …" with path), config repaired. Rate-limited (one per cause per session).

### 4.5.2 Settings window lifecycle (no resident UI)
- State in `UiHost`: `Option<Box<SettingsWindow>>`. `open_settings` → if `Some`, `ShowWindow(SW_RESTORE)` + `SetForegroundWindow`; else **create everything**: window → DComp device/target/visual → swap chain → D2D context → DWrite formats → `SettingsUi::new(...)`.
- **Window:** `WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX`, ex `WS_EX_NOREDIRECTIONBITMAP`; **760 × 540 DIP** (min 640 × 460), centered on the monitor under the cursor; custom title area (top 44 DIP) drawn by the UI kit; `WM_NCHITTEST` returns `HTCAPTION` for the drag region, `HTCLOSE`-like custom buttons are handled in client space. `WM_NCCALCSIZE` → 0 (full client). `DwmExtendFrameIntoClientArea(&MARGINS{-1,-1,-1,-1})` so the system backdrop shows through.
- **Visual material:**
  - Win11 22H2+ (build ≥ 22621): `DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW` (**acrylic**), `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND`, `DWMWA_USE_IMMERSIVE_DARK_MODE` per theme. The UI kit draws panels with translucent fills (e.g. `rgba(32,32,32,0.55)` dark) so acrylic shows through; the swap chain is premultiplied-alpha.
  - Win10 / earlier Win11: solid surface `#202124` (dark) / `#F3F3F3` (light) at 96 % alpha + 1 px hairline + DComp rounded clip (radius 8 DIP).
  - **M6 spike acceptance:** confirm DWM backdrop renders beneath a `WS_EX_NOREDIRECTIONBITMAP` + DComp window. If it does not on the target build, fallback = the solid surface path (feature flag `system_backdrop_blur = false`). Behavior is capability-driven; no code path assumes blur.
- **Content (all drawn by `pinlet-ui`, no free-text input to avoid IME complexity):**
  - *General:* Launch at login (toggle) · Show splash animation (toggle) · Splash duration (slider 0.8–1.5 s) · Restore widgets on start (toggle) · Theme (dropdown) · Reduce motion (dropdown).
  - *Hotkeys:* three `HotkeyCapture` controls (click → "Press keys…" → live capture via `WM_KEYDOWN/WM_SYSKEYDOWN` with modifier tracking → `ProbeHotkey` → green/red state; `Esc` cancels capture; `Backspace` clears to default).
  - *Widgets:* Default mode (segmented) · Default opacity (slider 20–100 %) · Wheel step (slider) · Always on top (toggle) · Lock aspect (toggle) · Refresh rate (dropdown: Manual, 1, 2, 5, 10, 15, 30, 60 fps) · When source closes (dropdown).
  - *Capture & Export:* Backend (dropdown) · Prefer window capture (toggle) · Save folder (read-only path + **Browse…** button → `IFileOpenDialog` with `FOS_PICKFOLDERS`, executed by the host, result via `set_save_dir`) · Format (PNG/JPEG segmented) · JPEG quality (slider) · Also copy when saving (toggle).
  - *Active widgets:* scrollable list: thumbnail-less rows (title, mode badge, size, opacity) with buttons **Show/Hide · Lock · Click-through · Close**; **Close all**.
  - *About:* version, license, repo link (opens via `ShellExecuteW`), "No network access, no telemetry" statement.
- **Apply model:** changes apply **immediately** (no OK/Apply buttons): `SettingsUi::take_changes()` → `AppEvent::SettingsChanged(Box<AppConfig>)` → reducer validates → `PersistConfig` (debounced 500 ms) + side effects (re-register hotkeys, set autostart, update default widget values for *new* widgets only).
- **Close:** `WM_CLOSE`/Esc/close button → `DestroyWindow`; `Drop` for `SettingsWindow` releases (in order) swap chain, D2D context, DWrite, DComp, window; drop `Arc<GfxDevice>` clone; `memtrim::trim()`; emit `SettingsClosed`. Verified in M6 by a memory check: private working set after close ≤ pre-open + 3 MB.
- **Input mapping:** `WM_MOUSEMOVE/LBUTTONDOWN/UP/MOUSEWHEEL/KEYDOWN/CHAR(none)` → `UiInput` (pure) → `SettingsUi::handle_input`; redraw only when `UiResponse.redraw`. Slider drags use `SetCapture`. Smooth hover/press transitions use a 120 ms tween driven by the same animating-mode loop (loop returns to `INFINITE` wait once all tweens end).
- **Accessibility (known gap, tracked):** v1 supports keyboard navigation (Tab/Shift+Tab/Space/Enter/Arrows) but **no UI Automation provider**; documented in `docs/adr/0001` and the README roadmap.

### 4.5.3 Main loop structure (`runtime/message_loop.rs`)
```text
loop {
    timeout = if animations.active() { animations.next_deadline() - now } else { INFINITE }
    MsgWaitForMultipleObjectsEx(0, null, timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
    while PeekMessageW(&msg, 0, 0, 0, PM_REMOVE) {
        if msg.message == WM_QUIT { return msg.wParam }
        TranslateMessage; DispatchMessageW
    }
    drain_event_channel()        // crossbeam try_recv loop → controller.handle(ev) → executor.run(cmds)
    animations.tick(now)         // splash / tween frames; render + Present
    debouncers.tick(now)         // config/state persistence timers
}
```
This keeps idle CPU at exactly zero and provides a single place where all state mutation occurs.

---

# Chapter 5 — System State Machine and Core Event Flow

## 5.1 Event-driven architecture (ASCII)

```
┌───────────────────────────────────────────────────────────────────────────────────────────┐
│                                   pinlet.exe  (one process)                               │
│                                                                                           │
│  ┌──────────────────────────── T0: UI / MAIN THREAD (owns EVERY HWND) ───────────────────┐ │
│  │                                                                                       │ │
│  │  Win32 message loop (MsgWaitForMultipleObjectsEx)                                     │ │
│  │      │                                                                                │ │
│  │      ├─ hidden msg window ── WM_HOTKEY ──────────┐                                    │ │
│  │      ├─ tray callback (WM_APP_TRAY) ─────────────┤                                    │ │
│  │      ├─ selection overlay windows ───────────────┤   AppEvent                         │ │
│  │      ├─ widget windows (NCHITTEST, wheel, menu) ─┼──────────────►  ┌────────────────┐ │ │
│  │      ├─ splash / settings windows ───────────────┤                 │ AppController  │ │ │
│  │      ├─ WM_DISPLAYCHANGE / DPI / TaskbarCreated ─┤                 │ (pure reducer, │ │ │
│  │      └─ WM_APP_WAKE (drain channel) ─────────────┘                 │  pinlet-core)  │ │ │
│  │                                                                    └───────┬────────┘ │ │
│  │                                                       Vec<AppCommand>      │          │ │
│  │                                                                            ▼          │ │
│  │                                               ┌──────────────────────────────────┐    │ │
│  │                                               │ CommandExecutor (pinlet-app)     │    │ │
│  │                                               │  → Platform trait calls          │    │ │
│  │                                               └───┬──────────┬──────────┬────────┘    │ │
│  │                                                   │          │          │             │ │
│  │     WindowOverlayEngine ◄─────────────────────────┘          │          │             │ │
│  │     TrayService / UiHost / Hotkeys / Clipboard ◄─────────────┘          │             │ │
│  │                                                                         │             │ │
│  │  GfxDevice (Arc, multithread-protected D3D11, D2D MT factory, DWrite)   │             │ │
│  └────────────────────────────▲────────────────────────────────────────────┼─────────────┘ │
│                               │ WM_APP_FRAME(widget_id) [coalesced,         │               │
│                               │ PostMessageW; no pixel data]                │ start/stop/   │
│                               │                                             │ set_fps/pause │
│  ┌──────────────── T1..Tn: CAPTURE WORKERS (lazy; 0 when no live widgets) ──▼─────────────┐ │
│  │  CaptureHub                                                                            │ │
│  │   ├─ "pinlet-dup-N"  one DXGI duplicator thread per monitor in use (shared)            │ │
│  │   │     AcquireNextFrame → dirty-rect test → GPU CopySubresourceRegion into            │ │
│  │   │     each subscriber's FrameTexture → coalesced notify                              │ │
│  │   ├─ WGC FrameArrived callbacks (system thread-pool, window-bound widgets)             │ │
│  │   └─ "pinlet-gdi"   BitBlt fallback poller (≤5 fps)                                    │ │
│  └────────────────────────────────────────────────────────────────────────────────────────┘ │
│                                                                                           │
│  ┌──────────── T_io: IO WORKER (spawned on first export/persist, idle-exits in 10 s) ─────┐ │
│  │   ExportRequest → PNG/JPEG encode → write file → AppEvent::ExportFinished              │ │
│  │   state.json / snapshot PNG writes (atomic)                                            │ │
│  └────────────────────────────────────────────────────────────────────────────────────────┘ │
└───────────────────────────────────────────────────────────────────────────────────────────┘
```

## 5.2 Threading and thread-safety rules

| Rule | Detail |
|---|---|
| **R1. HWND affinity** | Every `HWND` is created, used and destroyed on T0. Other threads only call `PostMessageW(hidden_hwnd, …)` (thread-safe by design). |
| **R2. One owner of state** | `AppController`, `WidgetRegistry`, `AppConfig` live on T0 only. No `Arc<Mutex<…>>` around domain state. |
| **R3. Events in, commands out** | Other threads speak to T0 only through `EventSink::send(AppEvent)` → `crossbeam_channel::unbounded` + `UiWaker::wake()`. The loop drains the channel after every wake. |
| **R4. No pixels on channels** | Frames never travel through channels. GPU textures are shared via the multithread-protected device; the notification is a coalesced `WM_APP_FRAME` (atomic flag per widget). |
| **R5. GPU sharing** | `ID3D11Multithread::SetMultithreadProtected(true)`; D2D factory `MULTI_THREADED`. Capture threads only call `CopySubresourceRegion`/`AcquireNextFrame`; D2D drawing is T0-only. |
| **R6. Shutdown ordering** | T0 sets an `AtomicBool stop` for each worker, calls `CaptureHub::shutdown()` (joins with 2 s timeout), then destroys windows, then drops `GfxDevice`. |
| **R7. Panics** | `panic=abort` + hook logging. Worker threads must not unwind into FFI callbacks (WGC callbacks wrapped in `catch_unwind` → convert to `StreamStatus::Fatal`). |
| **R8. Blocking calls** | Never block T0 on file IO, encoding, `AcquireNextFrame`, or COM calls into other processes (`IFileOpenDialog` is the only modal exception, run on T0 by design and only from Settings). |

## 5.3 State machine

Three **orthogonal regions** (kept in `AppState`):

```rust
pub enum Lifecycle { Booting, Splash, Running, ShuttingDown }
pub enum Interactive { Idle, Selecting }          // region 2
pub struct AppState { lifecycle: Lifecycle, interactive: Interactive, settings_open: bool,
                      config: AppConfig, widgets: WidgetRegistry, desktop: VirtualDesktop, next_export_id: u64 }
```

### 5.3.1 Lifecycle (program startup → … → exit)

```
                 Boot{autostart,no_splash}
 ┌─────────┐   ────────────────────────────►  decide splash?
 │ Booting │        emit RegisterHotkeys, UpdateTray, (optional) restore widgets
 └─────────┘                 │
            splash enabled ∧ !autostart ∧ !no_splash          otherwise
                     ▼                                             │
              ┌───────────┐  SplashFinished | Hotkey | skip        │
              │  Splash   │ ───────────────────────────────────────┤
              └───────────┘                                        ▼
                                                             ┌───────────┐
                         QuitRequested (any state)           │  Running  │◄──── all work happens here
                                  │                          └─────┬─────┘
                                  ▼                                │ QuitRequested / Tray::Quit
                           ┌──────────────┐◄─────────────────────────┘
                           │ ShuttingDown │  emit: CancelSelection, CloseSettings, PersistWidgets(if restore on),
                           └──────┬───────┘        StopStream* , DestroyWidget*, PersistConfig(flush), Quit
                                  ▼
                               exit(0)
```

### 5.3.2 Interactive region and the main user flow

```
 IDLE (tray standby) ──Hotkey(BeginSelection)/Tray::PinRegion──► SELECTING
   ▲                                                               │
   │                      Selection::Cancelled / Failed            │
   ├───────────────────────────────────────────────────────────────┤
   │                                                               │ Selection::Completed{rect, modifiers, window_hint}
   │                                                               ▼
   │                                          ┌──────────── decide by modifiers ────────────┐
   │                                          │ none   → PIN                                │
   │                                          │ Ctrl   → Export(Clipboard)                  │
   │                                          │ Shift  → Export(File)                       │
   │                                          │ Ctrl+Shift → Export(File + Clipboard)       │
   │                                          └──────────────────────────────────────────────┘
   │   PIN: id = alloc; state = WidgetState::from_selection(...)
   │        emit CreateWidget{state, initial_frame_from_selection:true}
   │        if default_mode == Live: emit StartStream{id, source = (window_hint ∧ caps.window_bound_capture
   │                                                                ∧ cfg.prefer_window_capture) ? Window : ScreenRegion}
   │        emit PersistWidgets, UpdateTray
   └─────────────────────────────────────────────────────────────── back to IDLE
```

**Per-widget sub-states (inside `WidgetRegistry`, driven by `Widget{id,event}` and `Stream{id,status}`):**

```
 Live/Ok ──TogglePause──► Live/PausedByUser ──TogglePause──► Live/Ok
 Live/Ok ──Stream::Recovering──► Live/CaptureLost ──Stream::Recovered──► Live/Ok
 Live/Ok ──Stream::SourceMinimized──► SourceMinimized ──SourceRestored──► Live/Ok
 Live/* ──Stream::SourceClosed──► SourceClosed ──(policy close)──► Destroyed
 Live/* ──ToggleMode──► Snapshot (emit StopStream, WidgetPatch{mode_snapshot_freeze})
 Snapshot ──ToggleMode──► Live (emit StartStream with remembered source)
 any ──Normal/Locked/ClickThrough via SetInteraction or ToggleClickThroughAll──► corresponding Interaction
 any ──Close/CloseRequested/Tray::CloseWidget──► Destroyed (emit StopStream?, DestroyWidget, PersistWidgets, UpdateTray)
```

### 5.3.3 Complete transition table (reducer contract — one unit test per row)

| # | State (L / I / settings) | Event | Guard | Next state | Commands emitted |
|---|---|---|---|---|---|
| 1 | Booting | `Boot` | splash on ∧ ¬autostart ∧ ¬flag | Splash | `RegisterHotkeys`, `UpdateTray`, `ShowSplash`, `PersistConfig?` (if repaired) |
| 2 | Booting | `Boot` | otherwise | Running | `RegisterHotkeys`, `UpdateTray`, (restore: `CreateWidget`+`StartStream` per persisted) |
| 3 | Splash | `SplashFinished` | — | Running | (restore widgets if enabled) |
| 4 | Splash | `Hotkey(BeginSelection)` | — | Running + Selecting | `DismissSplash`, `BeginSelection` |
| 5 | Running/Idle | `Hotkey(BeginSelection)` | — | Selecting | `BeginSelection` |
| 6 | Running/Selecting | `Hotkey(BeginSelection)` | — | Idle | `CancelSelection` |
| 7 | Running/Selecting | `Selection(Cancelled)` | — | Idle | — |
| 8 | Running/Selecting | `Selection(Failed(e))` | — | Idle | `Toast(Error, e)` |
| 9 | Running/Selecting | `Selection(Completed)` | no modifier | Idle | `CreateWidget`, [`StartStream`], `PersistWidgets`, `UpdateTray`, `UpdateSettingsWidgets?` |
| 10 | Running/Selecting | `Selection(Completed)` | Ctrl / Shift | Idle | `Export(...)` |
| 11 | Running/Idle | `Hotkey(ToggleClickThroughAll)` | — | same | `ApplyWidgetPatch*{interaction}` (toggle all: if any Normal → all ClickThrough, else all Normal), `PersistWidgets` when widgets exist |
| 12 | Running/Idle | `Hotkey(ToggleVisibilityAll)` | — | same | `ApplyWidgetPatch*{visible}`, `UpdateTray`, `PersistWidgets` when widgets exist |
| 13 | Running | `Widget{OpacityWheel}` | widget exists | same | `ApplyWidgetPatch{opacity}`, `PersistWidgets` |
| 14 | Running | `Widget{ScaleWheel}` | exists ∧ ¬Locked | same | `ApplyWidgetPatch{frame}`, `PersistWidgets` when the frame changes |
| 15 | Running | `Widget{Moved/Resized}` | exists | same | `PersistWidgets` (frame updated in registry only) |
| 16 | Running | `Widget{ContextAction(*)}` | exists | same | per §5.3.2 sub-state table |
| 17 | Running | `Tray(OpenSettings)` | settings closed | settings_open=true | `OpenSettings` |
| 18 | Running | `Tray(OpenSettings)` | settings open | same | `OpenSettings` (focus existing) |
| 19 | Running | `SettingsChanged(cfg)` | — | config updated | `PersistConfig`, [`RegisterHotkeys` if hotkeys differ], [`SetAutostart` if differs], `UpdateTray` |
| 20 | Running | `SettingsClosed` | — | settings_open=false | — |
| 21 | Running | `DisplaysChanged(d)` | — | desktop=d | per widget: `ApplyWidgetPatch{frame clamped}`, `UpdateStream` / restart; `PersistWidgets` |
| 22 | Running | `Stream{Recovering}` | — | health=CaptureLost | `ApplyWidgetPatch{health}` |
| 23 | Running | `Stream{SourceClosed}` | policy=Close | widget removed | `StopStream`, `DestroyWidget`, `PersistWidgets`, `UpdateTray` |
| 24 | Running | `ExportFinished(Ok(File p))` | — | same | `Toast(Info, "Saved to …")` |
| 25 | Running | `ExportFinished(Err)` | — | same | `Toast(Error, …)` |
| 26 | Running | `SecondInstanceLaunched` | — | same | `OpenSettings` |
| 27 | any | `QuitRequested` / `Tray(Quit)` | — | ShuttingDown | shutdown sequence (§5.3.1) then `Quit` |
| 28 | Running/Selecting | `DisplaysChanged` | — | Idle | `CancelSelection` (overlay geometry is stale) |
| 29 | Running | `HotkeyRegistrationFailed` | — | same | `Toast(Warn, …)`, `UpdateTray` (shows unavailable) |

### 5.3.4 Error and edge handling (normative)
- **Any `CreateWidget` failure** (`OverlayError::Gpu`) → controller removes the widget from the registry, emits `Toast(Error,"Couldn't create widget: …")`, state stays `Running/Idle`.
- **GPU device lost** (`DXGI_ERROR_DEVICE_REMOVED`) → `GfxDevice::rebuild()` on T0; all widget swap chains and capture textures are recreated; snapshot widgets re-upload from their cached PNG (`cache/snapshots/<id>.png` is written **at pin time for every snapshot widget** and for live widgets only when `restore_widgets_on_start`).
- **Sleep/resume (`WM_POWERBROADCAST`, `PBT_APMRESUMEAUTOMATIC`) and session unlock (`WTS_SESSION_UNLOCK` via `WTSRegisterSessionNotification`)** → force all streams to restart.
- **Shutdown guarantees:** no orphan windows; `Shell_NotifyIconW(NIM_DELETE)` always executed (also in the panic hook best-effort).

---

# Chapter 6 — Open-Source Engineering Standards and Contributor-Friendly Design

## 6.1 `README.md` information architecture

1. **Hero:** one-line pitch ("Pin any part of your screen as a floating, live widget") + 8-second looping GIF (select → pin → drag → wheel-opacity). Badges: CI, release, license, downloads, Windows 10/11.
2. **Why Pinlet** — 4 bullets: free & open (MIT/Apache), tiny (≈ 2 MB exe, ≈ 10 MB RAM idle), private (no network code, no telemetry), live (not just a screenshot).
3. **Quick start** — download → run → press `Ctrl+Alt+P` → drag. Table of mouse/keyboard gestures (release = pin; Ctrl = copy; Shift = save; wheel = opacity; Ctrl+wheel = scale; double-click = reset scale; right-click = menu; Esc = cancel).
4. **Features** — Live Region vs Live Window vs Snapshot (with the occlusion table from §4.3.4), multi-monitor/DPI, click-through, export, splash, settings.
5. **Install** — installer, portable ZIP (`pinlet.portable` marker), `winget` manifest (planned), build from source.
6. **Configuration** — location of `config.toml`, link to `docs/config-reference.md`.
7. **FAQ / Known limitations** — DRM content shows black; exclusive-fullscreen games; elevated windows & UAC; yellow border (never shown by Pinlet; Win10 falls back to screen-region mode); "Scroll inactive windows" setting required for wheel opacity; antivirus note (no hooks used).
8. **Privacy** — link to `docs/privacy.md` (no network, no telemetry, plain-text config).
9. **Architecture at a glance** — crate diagram + link to `docs/architecture.md`.
10. **Roadmap** — Windows 1.0 → macOS (ScreenCaptureKit) → Linux (Wayland portal/PipeWire, X11) → UI Automation accessibility → pointer overlay.
11. **Contributing** — dev setup (`rustup`, `cargo xtask check`), issue labels (`good first issue`, `platform: macos`), DCO, code of conduct.
12. **License** — dual MIT/Apache-2.0 notice + third-party licenses link.

## 6.2 License analysis and recommendation

| Option | Pros | Cons | Fit |
|---|---|---|---|
| MIT only | Simplest; max adoption | No explicit patent grant | Good |
| Apache-2.0 only | Explicit patent grant, NOTICE, contributor terms | Slightly heavier; incompatible with GPLv2-only | Good |
| **MIT OR Apache-2.0 (dual)** | **Rust-ecosystem convention; downstream picks; patent grant available; compatible with every dependency we use** | Two license files | **Recommended (D16)** |
| GPL/AGPL | Copyleft protection | Conflicts with "adopt freely"; scares contributors/companies | Rejected |

Governance details: SPDX header-free source (`license = "MIT OR Apache-2.0"` in every `Cargo.toml`); `cargo-deny` allow-list `MIT, Apache-2.0, BSD-2/3-Clause, ISC, Unicode-3.0, Zlib, CC0-1.0`; contribution is **inbound = outbound** (state in CONTRIBUTING) with **DCO sign-off** (`Signed-off-by`) enforced by a GitHub Action — no CLA friction. Trademark note: the name "Pinlet" is reserved for official builds (`TRADEMARKS.md` optional later). The Windows API usage involves no third-party code; icons/assets must be original or CC0 (stated in `assets/README`).

## 6.3 `docs/porting-guide.md` — specification

The file must contain exactly these sections:

1. **Goals & non-goals** of a port (match behavior, not implementation; keep memory/size philosophy).
2. **Architecture recap** (the crate graph, the "UI thread owns windows" rule, events-in/commands-out).
3. **What you implement** — a table mapping each trait in `pinlet-platform` to the macOS and Linux building blocks:

| Trait | Windows (done) | macOS (target) | Linux X11 | Linux Wayland |
|---|---|---|---|---|
| `ScreenCapturer` | DXGI Duplication / WGC / GDI | **ScreenCaptureKit** (macOS 12.3+; `SCStream` with `sourceRect`), CGDisplayStream fallback | XShm + XDamage | **xdg-desktop-portal ScreenCast + PipeWire** |
| `GlobalHotkeyManager` | `RegisterHotKey` | `RegisterEventHotKey` (Carbon) / `CGEventTap` (needs Accessibility perm) | `XGrabKey` | Portal `GlobalShortcuts` |
| `WindowOverlayEngine` | Win32 + DComp | `NSWindow` (borderless, `level = .floating`, `ignoresMouseEvents`, `alphaValue`) + CoreAnimation `CALayer` | X11 override-redirect + ARGB visual + `_NET_WM_STATE_ABOVE` | **layer-shell** (wlroots) / compositor-limited (document gaps) |
| `TrayService` | `Shell_NotifyIcon` | `NSStatusItem` | StatusNotifierItem (D-Bus) | StatusNotifierItem |
| `ClipboardService` | CF_DIB + PNG | `NSPasteboard` | `xclip` protocol (selection owner) | `wl-clipboard` protocol |
| `AutostartService` | HKCU Run | `SMAppService` / LaunchAgent plist | `~/.config/autostart/*.desktop` | same |
| `UiHost` | D2D `Painter` + DComp | `Painter` over **CoreGraphics/CoreText** in a `CAMetalLayer`/`NSView` | `Painter` over **tiny-skia + cosmic-text** or Cairo/Pango | same |
| `PlatformPaths` | `SHGetKnownFolderPath` | `NSSearchPathForDirectoriesInDomains` | XDG dirs | XDG dirs |

4. **Coordinate systems & DPI gotchas per OS** (macOS points vs pixels / Retina backing scale and the flipped y-axis; Wayland has no global coordinates ⇒ `VirtualDesktop` becomes per-output; X11 fractional scaling).
5. **Permissions** (macOS Screen Recording + Accessibility prompts: required UX flow and `PlatformCapabilities` flags; Wayland portal consent and "restore token" persistence).
6. **Capabilities matrix** — how to set `PlatformCapabilities` honestly; the controller *degrades by capability*, never by `cfg(target_os)`. Example: no `window_bound_capture` ⇒ screen-region mode only.
7. **Step-by-step bring-up plan** (copy the 8 milestones; the order for a port: paths → tray → hotkey → capture_once → overlay selection → widget windows → live stream → UiHost).
8. **Conformance checklist & test harness** — `pinlet-platform` ships `conformance/` tests (`cargo test -p pinlet-platform --features conformance`) that exercise each trait against a real backend: coordinate round trips, negative-origin monitors, `Opacity` bounds, hotkey conflict path, stream start/stop leak check.
9. **Style & process**: new crate `pinlet-platform-<os>`; `cfg` gating only in `pinlet-app/src/<os>_entry.rs`; file-size limit applies; CI job template; how to get a port merged (RFC issue → draft PR per trait).

## 6.4 Contributor-friendly engineering rules (put into `CONTRIBUTING.md`)

- `cargo xtask check` = `fmt --check` + `clippy -D warnings` + `test --workspace` + file-size check + `deny`.
- Core/UI crates are **pure** and run on all OSes in CI → contributors without Windows can still land logic/UI/animation changes.
- Every `unsafe` block carries a `// SAFETY:` comment (clippy `undocumented_unsafe_blocks = deny`).
- Every public trait method has a doc comment stating thread affinity and failure modes.
- `docs/adr/` records each major decision (ADR template included); PRs altering contracts must update `docs/architecture.md` Chapter 3.
- Labels & templates: `port_request.yml` issue form asks OS, version, compositor, capture API.

---

# Chapter 8 — Risk Register, Budgets, Definition of Done

## 8.1 Risk register (with the pre-decided mitigation)

| Risk | Likelihood | Impact | Pre-decided mitigation |
|---|---|---|---|
| `WS_EX_LAYERED` + `WS_EX_NOREDIRECTIONBITMAP` + DComp misbehaves on some builds (click-through) | Medium | Medium | M4 spike; fallback `HTTRANSPARENT` + empty `SetWindowRgn` (§4.3.3). |
| DWM acrylic doesn't render under DComp-only window | Medium | Low | Capability-driven solid fallback (M6 spike, ADR-0006). |
| WGC captured size ≠ extended frame bounds (invisible borders) | Medium | Medium | M7 calibration function + pixel-diff test (ADR-0007). |
| Desktop Duplication unavailable (RDP, some GPU drivers, hybrid GPU laptops) | Medium | High | GDI fallback backend (≤5 fps); log which backend is active; show it in Settings → About. |
| Hybrid-GPU laptops (`DuplicateOutput` fails when device is on the non-owning adapter) | Medium | Medium | Create the D3D11 device on the adapter that owns the output (`IDXGIOutput` → `GetParent` adapter); if mismatch for multiple outputs, create per-adapter devices in `GfxDevice` (keyed by adapter LUID) — handle only if observed; otherwise GDI fallback for that monitor. |
| Protected (DRM) or exclusive-fullscreen content captures black | Certain | Low | Documented limitation; `Unsupported` badge heuristic. |
| Hotkey conflicts / foreground-lock prevents overlay focus | Medium | Medium | Temporary Esc hotkey; mouse-only cancel (right-click); `AttachThreadInput` workaround only if M3 testing shows failures. |
| Wheel not delivered to non-focused widgets (setting off) | Low | Medium | README FAQ; no global hooks (antivirus/privacy). |
| Large "god" files or mismatched Windows API usage | High | Medium | 600-line CI gate, incremental milestone scoping, and verifying pinned `windows` crate API signatures against docs.rs. |
| `windows` crate API churn between versions | Medium | Low | Pin exact version in M1; upgrade only in dedicated PRs. |
| Accessibility gap (no UIA) | Certain | Medium | Documented roadmap item; keyboard navigation in v1. |
| SmartScreen "unknown publisher" warning for unsigned exe | Certain | Medium | Document; plan SignPath.io free OSS code signing after traction; publish SHA256SUMS. |

## 8.2 Budgets (CI/script-verified in M8; regressions fail review)

| Metric | Budget |
|---|---|
| `pinlet.exe` (release) | ≤ 3.5 MB |
| Installer | ≤ 4 MB |
| Idle private working set, no widgets | ≤ 12 MB |
| 3 live widgets | ≤ 65 MB (DD) / ≤ 70 MB (WGC) |
| Idle CPU | 0.0 % (no wakeups) |
| Idle thread count | ≤ 4 |
| Hotkey → overlay visible | ≤ 150 ms (dual 1440p VM) |
| Release → widget visible | ≤ 100 ms |
| Splash frame pacing | ≥ 95 % frames within ±2 ms of vsync |
| Source-line limit | ≤ 600 lines per `.rs` file |

## 8.3 Definition of Done for v1.0

1. All 8 milestone acceptance lists pass on a clean Windows 10 22H2 VM **and** a Windows 11 24H2 VM.
2. DPI matrix (§4.1.5) a–h passed and recorded in `docs/testing-windows.md`.
3. Budgets in §8.2 met and recorded in `docs/perf/`.
4. `cargo deny`, `cargo audit`, `clippy -D warnings`, tests green in CI on Windows; core/ui/platform tests green on Linux and macOS.
5. README, porting guide, config reference and privacy docs complete; LICENSE files and third-party notices present.
6. No network code in the binary (CI check: `cargo tree` has no networking crates; `dumpbin /imports` shows no `ws2_32`/`winhttp`/`wininet`).
7. Tag `v1.0.0` produces installer, portable ZIP and checksums via the release workflow.

## 8.4 After v1.0 — port order (informational)

macOS first (ScreenCaptureKit + AppKit are the closest match to the HAL), then Linux X11, then Linux Wayland (portal-limited; document capability gaps via `PlatformCapabilities`). Every port begins by implementing `PlatformPaths`, `TrayService`, `GlobalHotkeyManager`, then `capture_region_once`, and passes the conformance suite before any UI work.
