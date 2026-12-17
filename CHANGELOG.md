# Changelog

## [1.0.1] — Initial Public Release

First public open-source release of Pinlet for Windows 10/11 (x64).

### Added

- Windows Inno Setup installer (`installer/pinlet.iss`, bundled `installer/languages/ChineseSimplified.isl` and `installer/languages/ChineseTraditional.isl`, and build script `scripts/package-installer.ps1`):
  - Displays the installer language picker (`ShowLanguageDialog=yes`) covering all 8 Pinlet languages (`English`, `简体中文`, `繁體中文`, `日本語`, `한국어`, `Español`, `Français`, `Deutsch`), defaults to `D:\Pinlet` (falling back to `C:\Pinlet` when `D:\` does not exist), packages strictly `pinlet.exe` with Desktop and Start Menu shortcuts, guards upgrades/uninstalls via `AppMutex=Local\Pinlet.SingleInstance`, writes the chosen wizard language to `{app}\install_lang.txt` at `ssPostInstall`, and removes `{app}\install_lang.txt` plus `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Pinlet` on uninstall.
  - Added first-run installer language seed support (`AppLanguage::from_installer_lang`, `ConfigStore::load_with_initial_language`, and `install_lang.txt` lookup next to `pinlet.exe` in `pinlet-app::bootstrap`): applies only when `config.toml` does not yet exist, leaving `AppConfig::default()` (English) and portable ZIP behavior unchanged.
- Single-file portable ZIP packaging script (`scripts/package-zip.ps1`) that loads the local MSVC x64 toolchain and Windows Kits `x64\rc.exe`, builds `pinlet-app` in release mode (`x86_64-pc-windows-msvc`), and outputs `dist/Pinlet-v1.0.1-win64-portable.zip` containing strictly `pinlet.exe` at archive root.
- Workspace metadata set to version `1.0.1` with official repository URL `https://github.com/pinlet-dev/pinlet`; Settings **About** displays the URL as a clickable link (`IDC_HAND` hover cursor + Win32 `ShellExecuteW` launch) alongside the **Open repository** button.
- Settings **General** and **Hotkeys** inline help `?` icons and hover explanation cards:
  - Added 4 plain-language tooltip strings (`tooltip_ocr_hold_key`, `tooltip_hotkey_capture`, `tooltip_hotkey_widget`, `tooltip_hotkey_annotate`) synchronized across all 8 language packs in `crates/pinlet-core/src/i18n/`.
  - Rendered crisp `16px` circular `?` badges `6px` to the right of **OCR hold key** (`General`) and **Regular screenshot**, **Live Widget**, and **Screen Magnify & Annotate** (`Hotkeys`), with accent hover highlighting and elevated rounded tooltip cards (`≤ 260px` wide, soft shadow, high-contrast auto-wrapping text, automatic right/bottom edge clamping inside the Settings window).
  - Dismisses active tooltips immediately on pointer leave (`WM_MOUSEMOVE` + `TrackMouseEvent(TME_LEAVE)` / `WM_MOUSELEAVE`), moving off the icon, opening a dropdown, switching sidebar tabs, resizing/minimizing, or closing the Settings window.
- Manual mouse-wheel-driven **Scrolling Screenshot** (`滚动长截图`) launched directly from the post-selection toolbar after box selection in Regular Screenshot (`Ctrl+Alt+P`):
  - Pure-Rust `pinlet_core::scroll_capture` module (`ScrollStitcher`, `StitchStatus`, `place_preview_window`, `place_action_bar`): skips top/bottom `15%` sticky header/footer margins (`15%..85%` safe band) and right-edge scrollbars, extracts row hashes + coarse luminance profiles for candidate displacement search, verifies exact downward `delta_y` with pixel-by-pixel RGB SAD, seamlessly appends new rows without duplicating sticky bars (capped at `20,000 px`), deduplicates stationary/upward frames, reports `StitchStatus::LostOverlap` on oversized scroll jumps with seamless recovery on scroll-back, and generates proportional preview thumbnails.
  - Native Win32 scroll-capture overlay (`pinlet-platform-windows/src/overlay/scroll_capture/`): closes the frozen mask on entry, shows a click-through highlighted selection border (`WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST`), a compact real-time side long-image preview window (auto-placed right or left with cumulative height and `LostOverlap` warning banner), and a floating bottom action bar (**Copy**, **Save**, **Pin to Desktop**, **Cancel (Esc)**), all unconditionally excluded via `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`.
  - Background GDI frame grabber + stitcher worker driven by a `120ms` periodic cadence and a `WH_MOUSE_LL` global mouse-wheel hook with `80ms` post-scroll debounce so scrolling remains lag-free.
  - Synchronized scroll-capture labels and warning prompts across all 8 language packs in `crates/pinlet-core/src/i18n/`.
- Frozen-screen Color Picker & Offline OCR Text Selection across both Regular Screenshot (`Ctrl+Alt+P`) and Screen Magnify & Annotate (`Ctrl+Alt+Z`):
  - Pure-Rust `pinlet_core::ocr` module with `format_hex_color` (`#RRGGBB`), `format_rgb_color` (`R, G, B`), pixel sampling across negative multi-monitor coordinates, `OcrWordBox` / `OcrLineBox` in original virtual-desktop image space, `hit_test_ocr_word`, and `select_ocr_words_in_drag` (single-line sweep & multi-line box selection with English space insertion, direct CJK concatenation, and `\r\n` line breaks).
  - Silent background Windows WinRT OCR (`Windows.Media.Ocr` + `Windows.Graphics.Imaging`) on a dedicated MTA worker thread with automatic 4K/5K downscale + coordinate rescaling and graceful fallback when no language pack is installed.
  - Direct right-click-free text drag-to-copy & one-shot region OCR:
    - **Screen Magnify & Annotate (`Ctrl+Alt+Z`)**: strictly gates OCR word hover (`IDC_IBEAM`) and drag selection behind the configurable hold modifier `GeneralConfig::ocr_hold_modifier` (`OcrHoldModifier::Alt` default or `Shift`, `#[serde(default)]` backwards compatible, configurable under Settings → General) and suppresses OCR whenever the modifier is unheld or `Space` panning is active across every annotation tool (`Move`, `Brush`, `Arrow`, `Rect`, `Mosaic`, `Text`, `Eraser`, `ColorPicker`). Releasing the modifier immediately restores the active tool cursor and interaction.
    - **Regular Screenshot (`Ctrl+Alt+P`)**: adds **OCR Text** (`框选识字`, `CaptureMode::OcrRegion`) to the top mode switcher bar alongside Screenshot, Record Region, and Full Screen. Dragging a rectangle and releasing the left mouse button immediately extracts text inside the region, writes non-empty text to the clipboard with a floating toast, and closes the capture overlay without extra confirmation.
  - Standalone **Screen Color Picker** tool (`AnnotationTool::ColorPicker`) in Screen Magnify & Annotate (`Ctrl+Alt+Z`) right-click menu: switches to `IDC_CROSS`, displays the live 7×7 loupe + `#RRGGBB` + `RGB` floating tag (while still supporting wheel zoom & `Space` drag panning), and copies `#RRGGBB` with a quick toast + overlay exit on left-click or `Ctrl+C`.
- Screen Magnify & Annotate enhancements:
  - Added `Del` (`VK_DELETE`) whole text-box deletion with `Ctrl+Z` undo restoration (`selected_item_index`, `HistoryAction::DeleteItem`, `delete_selected_text_box`).
  - Added **Eraser** (`AnnotationTool::Eraser`, `AnnotationItem::EraserStroke`) restoring original frozen desktop pixels along chronological strokes with Thin/Medium/Thick (`8px`/`16px`/`32px`) brush widths, live circular cursor preview, and full `Ctrl+Z` undo.
  - Added Office-style draggable text boxes with unified `Ctrl+Z` undo.

### Changed

- Rewrote `README.md` and synchronized all 7 localized READMEs under `docs/i18n/` (`zh-CN`, `zh-TW`, `ja-JP`, `ko-KR`, `es-ES`, `fr-FR`, `de-DE`).
- Changed the default application language (`AppLanguage::default()`) to `EnUs` (English) so first-run portable launches start in English by default.
- Removed the startup Splash Screen so Pinlet transitions directly to `Lifecycle::Running` and registers hotkeys and the system tray icon immediately on launch (retaining backwards-compatible config deserialization and `--no-splash` CLI no-op).
- Finalized rounded-rectangle application, window, installer, and system tray icons (`assets/icons/app.ico`, `tray.ico`, `tray@2x.ico`).
- Replaced the opaque Win32 text-box edit backdrop in Screen Magnify & Annotate with a fully transparent Direct2D-rendered live text preview supporting Chinese IME composition.

### Fixed

- Added `Win32_System_Ole` to `pinlet-platform-windows`'s unconditional `windows` crate features so `--no-default-features` builds succeed cleanly in CI (`v1-regression` and `no-net-imports`).
- Updated `.github/workflows/ci.yml` and `.github/workflows/release.yml` to remove references to the retired `extension/` directory, guard tagged releases strictly on `refs/tags/v*`, align release asset names (`Pinlet-v1.0.1-win64-setup.exe` and `Pinlet-v1.0.1-win64-portable.zip`), and keep non-Windows workspace verification on Linux.

---

## Pre-Release Internal Iterations

The entries below summarize early internal development milestones completed prior to the initial public `v1.0.1` release.

### Live Web Widgets & Window Monitor (Internal Pre-Release)

- Added three-way `Ctrl+Alt+W` smart capture routing: zero-extension foreground browser URL probing via Windows UI Automation (`IUIAutomation::ElementFromHandle`, 20 ms budget + clipboard-preserving fallback), built-in interactive web preview workbench (Compact Bar and Full Workspace launcher styles), and read-only local desktop `WindowMonitor` via Windows Graphics Capture (`CreateForWindow`) with `DWMWA_CLOAK` source-window hiding and minimize-to-cloak interception.
- Added locked-viewport DirectComposition scaling (`SetTransform` + `SetClip`) for WebView2 widgets, in-place `NewWindowRequested` interception, independent per-widget audio mute/unmute (`ICoreWebView2_8::SetIsMuted`), configurable default always-on-top behavior, and consolidated right-click context menus.
- Retired the early experimental browser extension, `NativeMessagingHosts` registration, and named-pipe relay in favor of zero-extension UI Automation probing.

### Native Screen Recording & Multi-Language UI (Internal Pre-Release)

- Added native lightweight MP4 screen recording (region and full screen) via WGC + Windows Media Foundation `IMFSinkWriter` (H.264) with a capture-excluded control bar (`WDA_EXCLUDEFROMCAPTURE`), dual customizable save folders, and clickable completion notification cards.
- Added 8 built-in UI languages (`en-US`, `zh-CN`, `zh-TW`, `ja-JP`, `ko-KR`, `es-ES`, `fr-FR`, `de-DE`) plus Windows system locale resolution, live language switching, and a streamlined 4-tab Settings window (`General`, `Hotkeys`, `Save & Recording`, `About`).

### Core Architecture & Desktop Foundation (Internal Pre-Release)

- Built the layered Cargo workspace (`pinlet-core`, `pinlet-ui`, `pinlet-platform`, `pinlet-platform-windows`, `pinlet-app`, `xtask`) with zero Windows types in `pinlet-core`, `unsafe` strictly isolated to `pinlet-platform-windows`, and zero network/telemetry imports.
- Implemented virtual-desktop physical-pixel geometry, pure state-machine controller transitions (`t01`–`t29`), atomic versioned TOML configuration and JSON state persistence, single-instance Win32 message loop, global hotkeys, system tray, lazy shared D3D11/Direct2D/DirectComposition rendering, DXGI/WGC capture with GDI fallback, clipboard (`CF_DIBV5` / PNG), and PNG/JPEG file export.
