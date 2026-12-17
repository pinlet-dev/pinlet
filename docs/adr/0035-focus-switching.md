# ADR 0035 · Interactive focus and IME

The reducer owns the active widget and emits ordered input effects. The
platform maps those effects to Win32 and WebView2 calls. Interactive mode
temporarily clears `WS_EX_NOACTIVATE`, updates the window frame style and
requests foreground before moving focus into the page. The foreground
fallback attaches the two input queues for one request and detaches
them immediately. Esc and explicit toggles can restore the previous
foreground window. A confirmed focus loss leaves the chosen foreground
in place.

The window procedure forwards mouse input from the visible portal
through the inverse compositor transform. It tracks all pressed mouse
buttons for capture and emits WebView2's zero-argument leave event on
exit. The native window keeps the resize hit regions. IME composition
uses the host's composition notifications and a short grace interval
when WebView2 reports `VK_PROCESSKEY`.
[WebView2 accelerator contract](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controller#add_acceleratorkeypressed)

The picker and widget use the existing STA callbacks and main message
loop. The glow uses the same frame cadence as the native settings and
splash windows and removes its deadline at the end of the transition.

## S3 · Microsoft Pinyin

Windows 11 build 26300 with DPI 144. The widget accepted in-page
composition, candidate commit and Shift mode switching. Esc during
composition cleared the draft composition and kept Interactive mode.

For the region origin `(8,300)`, the field click was at physical
`(84,149)`, the monitor scale was 1.5 and the widget rendered at 1.0
physical px per CSS px. A solid backdrop isolated the candidate pixels.
The candidate band started near `(108,684)` before correction and near
`(96,240)` after moving only the logical Bounds origin.

Interactive mode mirrors the DirectComposition offset in the controller
Bounds origin. Where the monitor and portal scales differ, it also applies
the §3.7 scale split. The controller uses raw-pixel bounds and the monitor
raster scale, and its content zoom supplies the remaining scale. The
existing desktop viewport override holds layout dimensions. The candidate
band then began near `(60,156)`. Composition, a two-character commit,
Shift mode switching and Esc protection remained functional on that path.
The fixture's name input also composed and ended composition on Enter.
The desktop's Ctrl+Space trial still produced Pinyin composition on the
following key. Candidate placement across 100% and 125% desktops remains
open. [WebView2 raster and zoom controls](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controller3)

The probe reports the first differing 12 px tile on the desktop, so its
coordinates measure the candidate band's position with tile precision.
Local evidence is in `target/pinlet-verification/` under
`m11a-ime-position-before.json`, `m11a-ime-position-logical.json` and
`m11a-ime-position-before-detach.json`. This successful Release probe
preceded the final change to picker cancellation. During the final
retest the desktop did not deliver the test input, so that run could
not repeat the candidate placement measurement.

## S8 · Foreground acquisition

The Windows 11 Release run met the 99% threshold for each of the three
entry paths. The probe checked the foreground HWND and window style
after every request.

| Entry | Successful attempts |
| --- | ---: |
| Ctrl+Alt+I | 100/100 |
| Widget context menu | 100/100 |
| Tray Widgets submenu | 99/100 |

For the tray route, the harness delivered the shell callback to the
test instance, then used mouse input to choose the native menu item.
One tray attempt timed out while waiting for the focused state.
Two hundred subsequent enter/exit cycles changed private bytes by
`+1,757,184` and handles by `−6`. Both met the §7.4 limits.
The raw record is `target/pinlet-verification/m11a-focus-100.json`.

The earlier [WebView2 reclamation decision](0035-web-reclamation.md)
shares the number 0035 and remains a separate record.
