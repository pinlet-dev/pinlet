# Web Spatial Portal acceptance

## M9 headless coverage

- Run `cargo test --locked -p pinlet-core --test web_m9` for viewport lock,
  CSS and URL handling, cookie and frame validation, placement, picker
  geometry, input modes, reducer rows and schema migration.
- Run `cargo test --locked --workspace` on Windows MSVC and Linux. The
  `v1-regression` CI job runs the existing `t01`–`t29` and builds
  `pinlet-app` with `--no-default-features`. The `core-purity` job verifies
  the normal dependency graph and core imports.
- The root `testdata` fixtures cover the v1 state envelope and bare-array
  format. The Windows persistence tests check preservation of the original
  bytes, publication failure before state replacement and future-version files.
  `cookie_vectors.json` provides shared Rust and browser-companion vectors.
- Check source budgets with `sh scripts/check-file-size.sh --report` or
  `scripts/check-file-size.ps1 --report`.

Windows MSVC passed 444 tests with 19 native or timing checks ignored by
the default suite. Ubuntu 26.04 WSL passed its full 366-test workspace suite.
The 194 core Web tests and four HAL tests passed on both. The 29 unchanged
v1 reducer tests passed separately.

## Windows MSVC idle regression

Build the Release binary and run `scripts/measure-memory.ps1 -Scenario Idle`
on a signed-in Windows desktop with no previously running Pinlet process.
Compare peak private working set with the v1 observation for the same
sampling window. M9 permits a difference of at most 0.5 MiB.
[v1 baseline and sampling method](perf/README.md)

On Windows 11 build 26300 at 144 DPI, the 1,743,360-byte M9 Release build
peaked at 1,720,320 bytes of private working set and four threads over eight
samples after a 10-second settle. The recorded v1 peak was 1,753,088 bytes
with four threads. The difference was −32 KiB. The M9 Release import table
contained no network DLLs or WebView2 loader.

## M10 native engine

Run these checks from a Windows MSVC Developer PowerShell on a signed-in
desktop with the Evergreen Runtime.

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p pinlet-app --no-default-features
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
./scripts/check-file-size.ps1 --report
cargo tree -d -p pinlet-platform-windows
dumpbin /imports ./target/x86_64-pc-windows-msvc/release/pinlet.exe
```

Run the server in a separate terminal, then pin a clip by using a
portable copy of the Release executable.

```powershell
./scripts/serve-test-pages.ps1
```

```powershell
./pinlet.exe --no-splash --debug-web-clip http://127.0.0.1:8765/breakpoint.html --viewport 1200x800 --region 0,0,540,330
```

| Fixture | Check |
| --- | --- |
| `breakpoint.html` | Compare width, height, DPR, client width, layout label and resize count at 0.5×, 1×, 1.25× and 2×. |
| `ticker.html` | Close the source browser. Cover the widget and check that the counter advances about ten times per second. |
| `dashboard.html` | Compare an offset clip and the fixed header, sticky rows and scroll restoration with a desktop browser. |
| `login.html` | With restore enabled, pin the fixture, enter Interactive with Ctrl+Alt+I, set the demo cookies, quit and relaunch. The fixture shows persistent, session and HttpOnly presence. |
| `chat.html` | Check the nested scroll container, enter Interactive to send a test message, and check Pinyin input in the message and name fields. |
| `static.html` | Check first visible window timing, opacity, edge and Shift-reveal resize, and click-through. |

For a portable copy, create an empty `pinlet.portable` file alongside
the executable. Set `general.restore_widgets_on_start = true` in
`data/config.toml` to check immediate restoration. Set
`web.restore_mode = "dormant"` to check idle startup and use the
widget's **Load** action in the tray. Use
`PINLET_FORCE_NO_WEBVIEW2=1` to verify the missing-runtime path.
[Windows test matrix](testing-windows.md)

### Memory and process exit

Run the sampler with the local server active and Pinlet closed.
Each scenario starts its own portable profile. The JSON includes
per-second samples after the last close, exit-event timing, and gates.

```powershell
./scripts/measure-web.ps1 -Scenario cycle -Cycles 20
./scripts/measure-web.ps1 -Scenario one
```

| Gate | Windows 11 build 26300 result |
| --- | --- |
| G-IDLE | Passed. The cycle baseline was 1,753,088 bytes, four threads and 171 handles. |
| G-MEM-1 | Passed. Zero descendants at +10 s in 20 cycles. |
| G-MEM-2 | Passed. Maximum +15 s private working set 2,064,384 bytes and maximum increase 311,296 bytes. |
| G-MEM-3 | Failed. 7–11 threads and 316–392 handles at +15 s. |
| G-MEM-4 | Passed. Peak private bytes for one widget across the six fixtures was 250,785,792. |
| G-MEM-5 | Passed. Both sides of the first close/reopen used PID 9144. |
| G-MEM-6 | Failed because G-MEM-3 failed. Private-working-set range across the 20 cycles was 974,848 bytes. |

The Windows workspace passed 500 tests and skipped 19 native or timing
checks by default. All 56 named M10 tests and all 29 existing v1 reducer
tests passed. Final Release imports passed S0 in both configurations.
[Native observations](adr/0037-web-spikes.md)

### Desktop observations

After the source browser exited, the covered ticker ran for 600.056 s
at 10.0 Hz. In a separate test, the v1 DXGI mirror read the 2,400-pixel
backdrop through the capture exclusion while the Web window overlapped it.

The breakpoint page stayed at 1200 CSS px and finished with the expected
DPR at each tested scale. Chromium emitted one `resize` event per
final DPR change. The maintainer waived this observed event at the
M10 review. Check S5 in a 60 fps recording, the clip and gutter pixel
comparisons, the full Pin-mode matrix on mixed-DPI displays, and the
dormant tray Load and missing-runtime notification on the Windows test
desktop. [Viewport decision](adr/0034-viewport-portal.md)

## M11-A focus and picker

Run the reference server and copy the local `chat.html` URL. Press
Ctrl+Alt+W or choose **新建网页监控小组件…** from the tray. Type a draft in
the picker, select a region around the message field and release. The
new widget appears at the selected screen rectangle. Check the draft
with the widget's Interactive command and copy it back to a local editor.

Use the widget menu, the tray's Widgets submenu, or Ctrl+Alt+I over the
widget to enter Interactive. Check that the page receives clicks, both
wheel axes, clipboard shortcuts and typing. Resize at each edge and
move with Alt+drag. A page context menu uses the body and the Pinlet
menu uses the resize border. Check Esc, click-out, another widget,
hide-all and click-through as exit paths. The Web settings tab controls
startup restore, capacity, automatic entry after picking, glow color
and profile clearing. It probes WebView2 when the tab is first opened.

### S3 · Microsoft Pinyin

At 150% system scale and a 1.0 portal scale, Microsoft Pinyin entered
composition inside the cropped page. The final correction moved the
candidate band's top from y≈684 to y≈156 for a field click at y=149.
Space committed two Chinese characters in the textarea. The name input
entered composition and ended it on Enter. Shift switched modes and
Esc during composition kept Interactive mode. Check candidate placement
on 100% and 125% desktops and confirm the configured Ctrl+Space shortcut.
[Focus and IME decision](adr/0035-focus-switching.md)

### S6 · Controller handoff

The 150% picker handoff retained a nine-character draft, confirmed
by copying it from the new widget. The physical rectangle matched
the selection exactly. Cancelling a warm picker while a widget was live
kept the same browser PID past the three-second grace period. Repeat the
placement check on a negative-origin monitor and at mixed DPI.

### S8 · Foreground acquisition

The 100 trials per entry yielded 100 from Ctrl+Alt+I, 100 from the
widget's context menu and 99 from the tray Widgets submenu. The probe
injected the tray shell callback and clicked the resulting native menu.
Across 200 enter/exit cycles, private bytes grew by 1,757,184 and the
handle count dropped by six. [Focus measurements](adr/0035-focus-switching.md)

### Picker reclamation

```powershell
./scripts/measure-web.ps1 -Scenario picker -Cycles 20
./scripts/measure-web.ps1 -Scenario cycle -Interact -Cycles 3
```

The picker scenario supplies a loopback fixture to a portable test
instance and opens and closes actual picker HWNDs. The interactive
variant opens two widgets and enters Interactive using Ctrl+Alt+I
before closing both. Both scenarios record the post-close samples and
use the original G-MEM thresholds. The maintainer waived the M10
G-MEM-3/G-MEM-6 runtime residue and the single Final-DPR resize event
at the M10 review.

The final Release ran 20 picker cycles on Windows 11 build 26300.
G-MEM-1 passed in 20/20 cycles, and all 20 exit events were logged at
3,197–7,235 ms. G-MEM-2 passed with a +15 s private working set of
1,089,536–2,826,240 bytes against a 1,777,664-byte baseline. G-MEM-3
failed with 8–11 threads and 340–378 handles against 4 and 171. The
probe observed a thread starting in `EmbeddedBrowserWebView.dll` in
each of its three sampled cycles. Raw G-MEM-3 thresholds remain in force
in the script and it reports exit code 1 for that result.

In the first 20-cycle run, one browser process group was still present
at +10 s and was gone by +14 s. A trial that disconnected the picker
visual before close also had late exits. The final implementation
hides the cancelled WebView during the grace period and releases the
visual through the normal close path.

Local reports are under `target/pinlet-verification/` in
`m11a-memory-picker.json`, `m11a-picker-residue.json`, and
`m11a-memory-picker-before-detach.json`.
[Reclamation diagnosis](adr/0035-web-reclamation.md)

The Release before the picker cancellation adjustment completed three
two-widget Interactive cycles. G-MEM-1 and G-MEM-2 passed in all three
cycles. Private working set at +15 s was 1,421,312–2,138,112 bytes.
G-MEM-3 failed with 10 threads and 361–367 handles. The first reopen
within the grace window kept the same browser PID and passed G-MEM-5.
The final build's interactive replay stopped at the input step after
Windows failed to deliver pointer and hotkey input from the harness.
Recheck that variant from the local desktop. The completed result is
`target/pinlet-verification/m11a-memory-interact-before-detach.json`.

## M11-B companion

### Automated checks

```powershell
cargo test --workspace
node --test extension/
cargo xtask ext-id
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app --no-default-features --target-dir target/v1
./scripts/check-web-build.ps1
./scripts/check-file-size.ps1 -Report
```

`nh01–nh08`, `nm01–nm05`, `sd01–sd03`, `cv01–cv04`, `ps01–ps12`,
`rl01–rl03` and `js01–js12` cover the relay, registration, DACL, image check,
listener, viewport and extension. The pipe suite also feeds the state machine
10,000 generated frames. The M9 `f*`, `pr*`, `c*` and `pl*` tests run with
the full workspace suite. `pr17` feeds the browser captures through the frame,
protocol, cookie and placement contracts.

The `testdata/wire` create payloads were captured from the unpacked extension
in isolated Chrome 158.0.8127.108 and Edge 158.0.4370.61 profiles using the
localhost dashboard. The default profiles had no site grant. The refresh
payloads used the same extension code with a test-only loopback host permission
and pre-seeded consent, with one preference cookie in Chrome and a preference
plus an HttpOnly cookie in Edge. The values are synthetic reference data.

With the actual registered host, both browsers received `clip.ack` from a
portable Release instance. The Chrome action also cold-launched Pinlet.
The localhost server observed the refreshed preference cookie on WebView2's
reload, and the two active widgets were acknowledged. A PowerShell pipe
client was disconnected and logged. The test removed both registry entries
and the manifest on cleanup. [Recorded runs](perf/2026-12-07-web.json)

### Windows desktop and browser matrix

1. Enable the companion and verify its status is **Listening**. Load the
   included extension unpacked in Chrome and Edge. Verify **Ctrl+Q** on a
   fresh profile and test rebinding on the browser's extension shortcuts
   page. Test drag in both directions, Escape and right-click. Disable
   the companion and verify the pipe, both registry keys and manifest disappear.
2. Serve the local reference pages. Capture `dashboard.html` and compare the
   widget's client rectangle with the selected physical pixels. Test 100%,
   125% and 150% display scales, 50%, 100% and 125% browser zoom, and a monitor
   at negative x. Use a limit of 2 px on the native probe path and 12 px with
   `PINLET_DISABLE_PROBE=1`. Verify `ticker.html` keeps updating after the source
   browser closes.
3. On `http://127.0.0.1:8765/login.html`, grant the origin under
   **Non-HttpOnly** and verify the preference cookie arrives. Choose **All
   cookies** in Pinlet and in the extension, confirm the site grant and pin
   again to test the HttpOnly cookie. Change the browser preference and choose
   **Refresh login** to verify active widget reload. Revoke the origin, confirm
   transfer stops and check session promotion after restarting. Search only
   the synthetic test values and URL path in the test instance's logs to
   verify redaction.
4. Check the listener's DACL and first-instance restriction with a native
   Windows handle inspector. Verify remote access is rejected. Move an
   opted-in portable copy with its marker and data directory, then confirm
   both registry entries and the manifest point at the new location. Verify
   the uninstaller removes registrations in a disposable Windows profile.
5. Repeat on Windows 11 24H2 and Windows 10 22H2, including the runtime-missing
   path with `PINLET_FORCE_NO_WEBVIEW2=1` and the v1 DPI matrix.

### Resource checks

In a signed-in test account with the pipe and Chromium registrations free,
start `scripts/serve-test-pages.ps1` in a second terminal.

```powershell
./scripts/measure-web.ps1 -Scenario idle
./scripts/measure-web.ps1 -Scenario idle -Companion
./scripts/measure-web.ps1 -Scenario companion-cycle -Cycles 20
```

`companion-cycle` toggles the service ten times, samples listening idle,
then replays the real create fixture through the Native Messaging relay and
waits 15 seconds after each widget closes. This exercises the Win32 listener
and engine independently of desktop input. Browser gesture and placement
checks use the matrix above. [M11-B resource evidence](perf/2026-12-07-web.json)

### Windows 11 build 26300 results

| Final MSVC Release measurement | Result |
| --- | --- |
| Idle, companion off | 1,294,336 bytes private working set, 4 threads, 171 handles |
| Idle, companion listening | 1,773,568 bytes private working set, 4 threads, 174 handles |
| After ten companion on/off cycles | +1 handle over the cold baseline |
| After 20 relay pings | 20 replies, zero handle growth, 4 threads at +15 s |
| Active dashboard cycle | 190,918,656–237,121,536 bytes of sampled tree private bytes |
| After last widget close, three final cycles | No WebView2 descendants at +10 s. Private working set at +15 s was 1,327,104–1,937,408 bytes |
| G-MEM-3, three final cycles | Raw failure with 10 threads and 315–318 handles. The M10 sleeping-pool waiver applies as approved by the maintainer |
| Executables | 2,169,344 bytes with default features and 1,792,512 bytes without them. Both import tables passed the four-DLL guard |

The actual pipe DACL contained only the current user and SYSTEM and was
protected. A second server attempt returned Win32 error 231. Headless Chrome
and Edge acknowledged clips in 823 ms and 327 ms respectively as observed
from pointer release through the test driver. The Chrome run cold-launched
Pinlet. The original 20-cycle report predates the `serde_json` update.
The final build repeated idle and three short companion cycles.

G-IDLE, G-MEM-1 and G-MEM-2 passed in both series. The G-MEM-2 result leaves
D30 inactive. The full G-MEM-4–6 matrix and the eight-hour soak have no
new result in these runs. The standalone desktop checklist remains open.
[Detailed measurements and hashes](perf/2026-12-07-web.json)
