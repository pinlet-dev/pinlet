<div align="center">

# Pinlet

**Pin live interactive web widgets, capture scrolling screenshots, magnify with annotations, and copy text offline — a fast, native, zero-telemetry toolkit written in pure Rust.**

<p>
  <b>English</b> ·
  <a href="docs/i18n/README.zh-CN.md">简体中文</a> ·
  <a href="docs/i18n/README.zh-TW.md">繁體中文</a> ·
  <a href="docs/i18n/README.ja-JP.md">日本語</a> ·
  <a href="docs/i18n/README.ko-KR.md">한국어</a> ·
  <a href="docs/i18n/README.es-ES.md">Español</a> ·
  <a href="docs/i18n/README.fr-FR.md">Français</a> ·
  <a href="docs/i18n/README.de-DE.md">Deutsch</a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/tag/v1.0.1"><img alt="Release v1.0.1" src="https://img.shields.io/badge/release-v1.0.1-4C8DFF?style=flat-square" /></a>
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows%2010%20%2F%2011-x64-0078D4?style=flat-square&logo=windows&logoColor=white" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable%20%C2%B7%202021-B7410E?style=flat-square&logo=rust&logoColor=white" />
  <a href="#license"><img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2EA44F?style=flat-square" /></a>
</p>

<p>
  <a href="https://github.com/pinlet-dev/pinlet/releases/latest"><b>Download</b></a> &nbsp;·&nbsp;
  <a href="#key-features"><b>Features</b></a> &nbsp;·&nbsp;
  <a href="#supported-languages"><b>Languages</b></a> &nbsp;·&nbsp;
  <a href="#default-shortcuts--controls"><b>Shortcuts</b></a> &nbsp;·&nbsp;
  <a href="#architecture--building-from-source"><b>Build from Source</b></a>
</p>

<img src="assets/banner.jpeg" alt="Pinlet: live interactive web widgets, scrolling screenshots, zoom and annotation, and offline OCR for Windows" width="100%" />

</div>

## Table of Contents

- [Key Features](#key-features)
- [Supported Languages](#supported-languages)
- [Download & Installation](#download--installation)
- [Default Shortcuts & Controls](#default-shortcuts--controls)
- [Architecture & Building from Source](#architecture--building-from-source)
- [License](#license)

## Key Features

- **Live, interactive web widgets on your desktop.** Press `Ctrl+Alt+W` to pin a region of a web page or app window as an always-on-top floating card. Unlike traditional pin tools that can only pin a static, frozen image, Pinlet's web widgets are **fully real-time and directly interactive**: you can **click buttons, scroll pages, type search queries and operate web apps** right inside the card, without switching back to the browser. Widgets keep refreshing in the background after you hide or minimize the original window. You can adjust opacity, lock position, enable mouse click-through, or switch between **Live** and **Snapshot** mode at any time.
- **Region screenshot in one keystroke.** Press `Ctrl+Alt+P` to freeze the screen, including across multiple monitors. Drag a region, then copy it, save it as PNG or JPEG, or pin it to the desktop.
- **Long screenshots, stitched while you scroll.** After you select a region, choose **Scroll Capture** and scroll the target window with your mouse wheel. Pinlet stitches the frames in real time and shows a live side preview. Sticky headers, footers and scrollbars are not repeated. Images can be up to 20,000 px tall.
- **Screen recording without extra software.** Switch the capture bar to **Record region** or **Full screen**, or start a recording from the tray. You can pause, resume, discard, or **Stop & Save** to an `.mp4` file. The frame rate is configurable.
- **Optical zoom with rich annotations.** Press `Ctrl+Alt+Z` to freeze the screen. Scroll to zoom in on fine details and hold `Space` to pan. You can mark up the screen with a brush, arrows, rectangles, mosaic, an eraser and **draggable text boxes**. The **screen color picker** copies any pixel as `#RRGGBB`. Use `Ctrl+Z` to undo and `Ctrl+C` to copy the result.
- **Select and copy text offline with a modifier key.** In zoom mode, hold `Alt` (or `Shift`, configurable) and drag across text on screen. The text is on your clipboard when you release. In the screenshot bar, **OCR Text** mode copies all the text inside a box. Recognition uses the on-device Windows OCR engine, so nothing is uploaded.
- **Pure Rust with zero telemetry.** Pinlet is a single native `pinlet.exe` with no analytics, accounts, update checks or network code of its own. Web widgets render pages through the Microsoft Edge WebView2 Runtime only when you pin a web page. See [Privacy and storage](docs/privacy.md).
- **Built-in plain-language help.** Hover over the `?` icons on the Settings page for a short explanation of what each hotkey and the OCR hold key does. You don't need to read a manual first.

<table align="center">
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="assets/feature-widgets.jpeg" alt="Interactive real-time web widgets pinned on the desktop" width="100%" />
      <br /><b>Interactive Real-Time Web Widgets</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>W</kbd>
      <p><sub>Pin a live web page or app region as an always-on-top card. Click, scroll and type inside it without switching back to the browser.</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="assets/feature-scroll.jpeg" alt="Scrolling capture stitching a long screenshot" width="100%" />
      <br /><b>Scrolling Capture &amp; Long Screenshots</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>P</kbd> &rarr; <b>Scroll Capture</b>
      <p><sub>Scroll with your mouse wheel while Pinlet stitches frames in real time, up to 20,000 px tall, without repeating sticky headers.</sub></p>
    </td>
  </tr>
  <tr>
    <td align="center" valign="top" width="50%">
      <img src="assets/feature-zoom.jpeg" alt="Optical zoom with on-screen annotations" width="100%" />
      <br /><b>Optical Zoom &amp; Rich Annotation</b><br />
      <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Z</kbd>
      <p><sub>Freeze the screen, zoom into fine details, and mark it up with brush, arrows, shapes, mosaic, text boxes and a color picker.</sub></p>
    </td>
    <td align="center" valign="top" width="50%">
      <img src="assets/feature-ocr.jpeg" alt="Offline OCR text extraction from the screen" width="100%" />
      <br /><b>Offline OCR Text Extraction</b><br />
      <kbd>Alt</kbd> / <kbd>Shift</kbd> + Drag
      <p><sub>Drag across any on-screen text and it lands on your clipboard, recognized by the on-device Windows OCR engine. Nothing is uploaded.</sub></p>
    </td>
  </tr>
</table>

## Supported Languages

Pinlet ships with **8 built-in UI languages**. You can switch languages at any time in **Settings → General → Language**.

| Code    | Native name | English name          |
| ------- | ----------- | --------------------- |
| `en-US` | English     | English               |
| `zh-CN` | 简体中文    | Chinese (Simplified)  |
| `zh-TW` | 繁體中文    | Chinese (Traditional) |
| `ja-JP` | 日本語      | Japanese              |
| `ko-KR` | 한국어      | Korean                |
| `es-ES` | Español     | Spanish               |
| `fr-FR` | Français    | French                |
| `de-DE` | Deutsch     | German                |

How the language is chosen:

- **Follow System:** Pinlet uses your Windows display language when it is one of the languages above. Any language that is not built in **automatically falls back to English**. Chinese locales map by script or region: `Hans`/`CN`/`SG` uses Simplified Chinese, `Hant`/`TW`/`HK` uses Traditional Chinese, and any other Chinese locale uses English.
- **Installer version:** The language you select in the setup wizard is also used for Pinlet's first launch.
- **Portable version:** Pinlet **starts in English** by default. Change the language in Settings if you need to.

## Download & Installation

Get the latest build from the [latest release page](https://github.com/pinlet-dev/pinlet/releases/latest), then choose the installer or the portable package.

| | Installer | Portable |
| --- | --- | --- |
| **File** | `Pinlet-v1.0.1-win64-setup.exe` | `Pinlet-v1.0.1-win64-portable.zip` |
| **Setup** | Guided wizard with Start Menu and optional desktop shortcuts | Extract and run the single `pinlet.exe` |
| **Language** | Selected in the wizard and applied on first launch | English by default (change it in Settings) |
| **Install location** | `D:\Pinlet` by default, or `C:\Pinlet` if there is no D drive | Any folder you choose |
| **Admin rights** | Not required (per-user install) | Not required |
| **Uninstall** | Windows **Apps & features** | Delete the folder |

**System requirements:** Windows 10 (1903+) or Windows 11, 64-bit (x64).

> [!NOTE]
> Screenshots, recording, zoom, annotation and OCR work without any extra runtime. Web widgets need the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/), which comes preinstalled on Windows 11 and most up-to-date Windows 10 systems. To recognize text, Windows needs an OCR language pack for the text's language (Settings → Time & language → Language).

## Default Shortcuts & Controls

| Shortcut / Action | What it does |
| --- | --- |
| `Ctrl+Alt+P` | **Regular screenshot.** Freezes the screen so you can capture a region, start a scrolling screenshot, record the screen or a region, or copy text with **OCR Text** mode. |
| `Ctrl+Alt+W` | **Live interactive widget.** Pins a live region of the current web page or app window as an always-on-top floating card. Web widgets stay fully interactive: click, scroll and type right inside the card. On the desktop, it opens the built-in web picker. |
| `Ctrl+Alt+Z` | **Screen zoom & annotate.** Freezes the screen for zooming, drawing, adding text and picking colors. |
| `Alt/Shift + Drag` | In zoom & annotate mode, hold the OCR key (`Alt` by default, `Shift` optional) and drag across on-screen text. The text is copied when you release. |
| `Mouse Wheel` | Zooms in or out in zoom & annotate mode. Adjusts a widget's opacity when you hover over it. Drives the scrolling screenshot in the target window. |

You can change the hotkeys in **Settings → Hotkeys** and the OCR hold key in **Settings → General**. Other useful keys while annotating: `Space` + drag to pan, `Ctrl+Z` to undo, `Ctrl+C` to copy, `Del` to remove a selected text box, `Enter` to commit text (`Shift+Enter` for a new line), and `Esc` to exit.

> [!TIP]
> To scroll a widget that doesn't have focus, turn on **Scroll inactive windows when hovering over them** in Windows mouse settings.

## Architecture & Building from Source

Pinlet is a layered Cargo workspace. Platform-independent logic lives in a pure, testable core. All Win32 and `unsafe` code is isolated in a single platform crate.

```text
pinlet/
├── crates/
│   ├── pinlet-app/               # Composition root: bootstrap, CLI, executors, persistence → pinlet.exe
│   ├── pinlet-ui/                # Immediate-mode UI kit and the Settings surface (theme, easing, painter)
│   ├── pinlet-core/              # Pure Rust logic, no Windows types
│   │   └── src/
│   │       ├── controller/       #   App state machine / reducer
│   │       ├── config/           #   config.toml model, defaults, validation
│   │       ├── i18n/             #   8 built-in language packs + locale resolution
│   │       ├── geometry/         #   Virtual-desktop physical-pixel geometry
│   │       ├── selection/        #   Region selection
│   │       ├── scroll_capture/   #   Scrolling-screenshot stitcher
│   │       ├── screen_annotate/  #   Zoom & annotation model
│   │       ├── ocr/              #   OCR word hit-testing and selection
│   │       ├── widget/  web/     #   Floating widget and web widget models
│   │       └── export/  hotkey/  #   Image export, hotkey parsing
│   ├── pinlet-platform/          # Platform abstraction traits (capture, overlay, tray, clipboard, …)
│   └── pinlet-platform-windows/  # Win32 / Direct3D / WGC / WebView2 / WinRT OCR implementation (only crate with `unsafe`)
├── installer/                    # Inno Setup script + extra wizard languages
├── scripts/                      # Packaging and verification scripts
├── assets/                       # App/tray icon resources and README showcase images
├── docs/                         # Architecture, ADRs, privacy, testing guides
└── xtask/                        # Workspace automation
```

**Prerequisites:** the Rust stable toolchain (MSVC) and Visual Studio Build Tools with the C++ x64 tools and the Windows SDK.

```powershell
# 1. Add the MSVC target
rustup target add x86_64-pc-windows-msvc

# 2. Build the release binary
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
# Output: target\x86_64-pc-windows-msvc\release\pinlet.exe

# 3. (Optional) Run the same checks as CI
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 4. (Optional) Package
.\scripts\package-zip.ps1        # dist\Pinlet-v1.0.1-win64-portable.zip
.\scripts\package-installer.ps1  # dist\Pinlet-v1.0.1-win64-setup.exe (requires Inno Setup 6)
```

For more detail, see the [architecture](docs/architecture.md), the [v2 architecture delta](docs/architecture-v2.md), the [configuration reference](docs/config-reference.md) and the [contributor guide](CONTRIBUTING.md).

## License

Pinlet is dual-licensed under either of the following, at your option:

- MIT License ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

SPDX: `MIT OR Apache-2.0`. Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion in Pinlet is dual-licensed as above, without any additional terms or conditions.

JPEG export uses `jpeg-encoder`. This software is based in part on the work of the Independent JPEG Group.
