# ADR 0037 · M10 WebView2 spikes

## S0 · Static loader and release budgets

The first probe built the M9 tag (`8fb8533`) with the M10 feature wiring
and a reachable branch that references both
`GetAvailableCoreWebView2BrowserVersionString` and
`CreateCoreWebView2EnvironmentWithOptions`. The probe branch stayed in an
isolated source copy. Both builds used Rust 1.100.1, MSVC 14.44.35207, the
workspace Release profile and the `x86_64-pc-windows-msvc` target.

| Build | Bytes | Delta from M9 | Budget | Forbidden imports |
| --- | ---: | ---: | ---: | --- |
| Default with loader retained | 1,780,736 | +37,376 | 5,000,000 | None |
| `--no-default-features` | 1,743,360 | 0 | 3,500,000 | None |

`dumpbin /imports` showed no `ws2_32.dll`, `winhttp.dll`,
`wininet.dll`, `mswsock.dll`, or `WebView2Loader.dll` in either build.
`cargo tree -d -p pinlet-platform-windows` reported no duplicate
`windows` or `windows-core`. The binding and backend converge on
`windows 0.62.2` and `windows-core 0.62.2` with `webview2-com 0.39.1`.
The app's no-default-features graph excludes the WebView2 crates.

Local evidence is under `target/pinlet-verification/m10-s0/` in the
`imports-*.log`, `tree-*.log`, and `release-*.log` files.

The final Release recheck used the same target and toolchain.

| Build | Bytes | Delta from M9 | Forbidden imports |
| --- | ---: | ---: | --- |
| Default | 1,937,920 | +194,560 | None |
| `--no-default-features` | 1,771,008 | +27,648 | None |

The final app still resolves `webview2-com 0.39.1`,
`windows 0.62.2`, and `windows-core 0.62.2`. Without defaults, the app
dependency graph excludes the WebView2 packages. See
`target/pinlet-verification/m10-final-s0.json` and
`m10-final-imports-{web,no-web}.log` in the same directory.

## Native spikes

Windows 11 build 26300, 2560 × 1600 at 144 DPI, with Evergreen Runtime
158.0.4370.61. Timing samples use the default Release executable in a
fresh portable profile.

| ID | Result |
| --- | --- |
| S1 | The normal STA loop created visible widgets in 352–577 ms cold over 20 three-widget runs. Reopening three in the grace period took 124 ms. The measurement observes window visibility after navigation on the local fixtures. |
| S2 | Logical Bounds alone exposed transient layout widths from 600 to 2400 CSS pixels. With the desktop viewport override, `breakpoint.html` stayed at 1200 CSS px across every sampled resize callback and finalized at 1200 × 800 with DPR 0.5, 1.0, 1.25 and 2.0. Client width also stayed 1200 with a zero-gutter source. Chromium emitted one `resize` per Final DPR change. The zero-event target remains open. |
| S4 | After closing the isolated source Edge process, a topmost test window covered the widget for 600.056 s. The ticker advanced 6,000 times at 10.0 Hz. The default arguments omit `--hide-scrollbars`. The zero-gutter fixture retained its 1200 CSS px client width at all four tested scales. |
| S5 | Final-commit flash count needs a 60 fps visual recording. |
| S9 | All 20 cycles logged `BrowserProcessExited` within 3,182–3,250 ms of last close. No WebView2 descendants remained at +10 s and the largest +15 s private working set was 2,064,384 bytes. G-MEM-3 failed on threads and handles, so G-MEM-6 also failed. [Reclamation diagnosis](0035-web-reclamation.md) |
| S10 | `GetWindowDisplayAffinity` returned 0x11 at every tested scale. An overlapping v1 ScreenRegion widget rendered all 2,400 expected backdrop pixels on the Desktop Duplication path. The probe checked that the Web HWND was above the fixture and counted two DXGI copies. |

The same-host login fixture promoted two session cookies on quit. In a
new Pinlet process, two independently loaded widgets reported the
persistent, session and HttpOnly cookies present and used the same
browser PID. The second widget also retained its saved frame and 0.8
opacity. Immediate restoration spaces creation requests at 150 ms.
Controller completions follow the runtime's own timing. Dormant
startup created zero windows and zero browser children. With
`PINLET_FORCE_NO_WEBVIEW2=1`, the process logged one runtime
diagnostic and created zero web windows or profile directories.

Native evidence is under `target/pinlet-verification/` in
`m10-viewport-release.json`, `m10-login-shared.json`,
`m10-web-cycle.json`, `m10-web-one.json`, and
`m10-residue-handles.json`. The source disconnect and cover record is
`m10-ticker-cover.json`. The mirror readback is `m10-capture-affinity.json`.
