# Windows testing

## v2.1 · Language

The native settings test verifies language selection and the caption update on
the same HWND. Run it from a signed-in desktop with DirectComposition.

```powershell
cargo test -p pinlet-platform-windows native_ui_switches_language_on_the_existing_settings_window -- --ignored --nocapture
```

- Open Settings → General → Language. Switch among a CJK language and a
  European language at 100% and 150% scaling. Check that the settings tabs,
  recording prompts, and popup options remain readable.
- Reopen the tray menu and the context menus of one image widget and one web
  widget. Open the web picker and confirm that its toolbar uses the chosen
  language. Pin or save a region to exercise a notification.
- Restart Pinlet and confirm the choice persists. Switch to **Follow System**
  and compare the UI with the Windows user locale.
- With a web widget open, change to an explicit language and check that the
  page remains open. Close the picker and web widgets, wait for the runtime to
  finish draining, then open the picker again to test the new environment language.

## v2.1 · Web hotkeys

Run the native recording and registration test on a signed-in Windows desktop.

```powershell
cargo test -p pinlet-platform-windows native_ui_records_and_registers_web_hotkeys -- --ignored --nocapture
```

In Settings → Hotkeys, record a new shortcut for each web action. Bind both
actions to the same shortcut to check conflict feedback. Close Settings,
trigger the web picker with its new shortcut, and toggle an open web widget
with the other shortcut. Restart Pinlet and check both assignments.

## v2.1 · Capture exclusion

Run the native window-affinity tests from a signed-in Windows desktop.

```powershell
cargo test -p pinlet-platform-windows native_capture_affinity_ -- --ignored --nocapture --test-threads=1
```

With image and web widgets open, toggle capture exclusion in Settings →
General and capture the desktop with a system screenshot tool. Check both
states for the two widgets and the Settings window. Open a new web picker
with each setting, then restart Pinlet and check that the last choice persists.

## Milestone 2 · Step 1

Use stable Rust, MSVC, and the Windows SDK to check the workspace and build
the release executable from the workspace root.

```powershell
cargo xtask check
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
cargo check --locked --workspace --all-targets --target x86_64-unknown-linux-gnu
```

The cross-check requires the `x86_64-unknown-linux-gnu` Rust target. The
standard Windows tests also create message-only windows to check reentrant
dispatch and cleanup during creation and destruction.

### Embedded resources and startup DPI

The Windows SDK's `mt.exe` can extract and validate manifest resource 1.

```powershell
$exe = 'target/x86_64-pc-windows-msvc/release/pinlet.exe'
mt.exe -nologo "-inputresource:$exe;#1" -out:target/pinlet.extracted.manifest
mt.exe -nologo -manifest target/pinlet.extracted.manifest -validate_manifest
```

Check PerMonitorV2, `true/pm`, `longPathAware=true`, UTF-8, the Windows 10/11
compatibility GUID, and the `asInvoker` trust level against §2. Verify that
Explorer can extract the app icon and that
Windows file properties show the Cargo package version. The tray resource
group at ID 102 contains 16, 20, 24, 32, and 48 px images.

### System and monitor probes

The ignored probes read settings from a signed-in Windows 10 build 19041+ or
Windows 11 desktop session.

```powershell
cargo test --locked -p pinlet-platform-windows probe_windows -- --ignored --nocapture --test-threads=1
```

- Check the reported build against `winver`. Switch the Windows app color mode
  and animation-effects setting, then rerun the probe and compare the output.
- Check desktop bounds, work areas, primary flag, effective DPI, and refresh
  rates against Display Settings. An unknown refresh rate is printed as zero.
- Try a 100% primary with a 150% secondary on the right, left, and above.
  Expect negative X on the left and negative Y above. The probe compares each
  monitor's DPI to a hidden temporary window on that monitor. Repeat with
  125%/175% scaling and a rotated secondary.

## Milestone 2 · Step 2

Run the Release executable from a signed-in Windows desktop. Read the
diagnostics from the log directory described in step 3.

- Start a second copy while the first is running. The second should exit with
  code 0. Check that the first reports a Settings request and keeps its tray icon.
- Press Ctrl+Alt+P twice, with a pause between presses. Each press should reach
  the controller, which resets the placeholder selection to idle. The selection
  notification appears at most once per session for the same cause.
- With Pinlet closed, register Ctrl+Alt+P in another app and start Pinlet. Verify
  that the tray menu shows `hotkey unavailable` and that the other actions remain
  available. On quit, verify that Pinlet's registrations are released.
- Click the tray icon once and double-click once. Each gesture should produce one
  Settings action. Right-click to check the menu, including Quit, and middle-click
  to request selection. The runtime shell logs Settings actions for this milestone.
- Restart Explorer on the test VM and verify that the icon returns. Use the
  left, right, or upper secondary monitor to check the tray menu's anchor where
  the Windows taskbar can be placed there. Change the display layout and resume
  from sleep to exercise the desktop refresh path.

## Milestone 2 · Step 3

### Release size and idle budgets

Close running copies of Pinlet and build with the workspace commands in step 1.
Sample idle memory and threads from the signed-in Windows desktop.

```powershell
$exe = (Resolve-Path -LiteralPath 'target/x86_64-pc-windows-msvc/release/pinlet.exe').Path
if ((Get-Item -LiteralPath $exe).Length -ge 2.5MB) {
    throw 'Release executable must be smaller than 2.5 MB.'
}
$sample = & .\scripts\measure-memory.ps1 -ExePath $exe | ConvertFrom-Json
$sample
if ($sample.PrivateWorkingSet -gt 10MB -or $sample.Threads -gt 4) {
    throw 'Pinlet exceeded the idle working set or thread budget.'
}
```

The script starts a fresh instance with `--no-splash`, waits 10 seconds,
prints private and total working set in bytes plus thread and handle counts,
and closes its child. Private working set comes from the process memory API
or the PID-matched Windows performance counter on older builds.
[Microsoft's process memory counters](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2)

### Startup and configuration

- On a Windows 10 VM below build 19041, launch Pinlet and verify that it
  displays the unsupported-Windows dialog and exits. On supported Windows,
  verify `Per-Monitor (V2)` in Process Explorer and check the mixed-scaling
  monitor geometry in the startup log.
- On a clean test profile, verify that the first launch creates
  `%APPDATA%\Pinlet\config.toml` and a UTC daily `pinlet.YYYY-MM-DD.log` in
  `%LOCALAPPDATA%\Pinlet\logs`. Check that daily rotation retains at most three
  Pinlet log files. The screenshot directory defaults to `Pictures\Pinlet`.
- For an isolated portable test, copy the release executable into a new
  folder under `target` and create an empty `pinlet.portable` file beside it.
  Launch the copy and verify that it writes `data\config.toml` and logs below
  `data\logs`. The portable defaults for cache and exports resolve to
  `data\cache` and `data\Pictures`. Use this copy for tests that edit or
  corrupt the configuration. A malformed TOML file should be backed up and
  repaired, with one repair warning per session.
- Launch with `--autostart` and then `--no-splash` in separate sessions.
  Verify both flags reach Boot and skip its splash command. Use
  `--log-level debug` to inspect startup diagnostics beyond the default
  `info` level. Run the executable with `--quit` from a second process, then
  again with Pinlet closed. Verify clean shutdown in the first case and a
  successful no-op in the second.
- In the test profile, toggle **Launch at login** from the tray. Verify the
  menu checkmark and `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
  value `Pinlet`. Its data should be the quoted executable path followed by
  ` --autostart`. Toggle it off and verify that the value is removed.
  After a rapid pair of changes, verify that the latest setting is saved after
  the 500 ms debounce. Quit immediately after a change to check the final flush.
- Repeat the tray and hotkey checks in step 2 on the final build. Verify
  `BeginSelection` in the log and the **Selection coming in M3** balloon.

## Milestone 3 · Step 1

Run the ordinary workspace checks and the hardware smoke test on a signed-in
Windows desktop with a Direct3D 11 hardware adapter.

```powershell
cargo xtask check
cargo test --locked -p pinlet-platform-windows native_gpu_smoke -- --ignored --nocapture --test-threads=1
cargo check --locked --workspace --all-targets --target x86_64-unknown-linux-gnu
```

The smoke test creates a hidden, non-redirection window and a composition
surface. It checks cross-thread device acquisition, swap-chain parameters,
byte-for-byte BGRA8 texture readback, rendered premultiplied pixels at the
window DPI, text measurement, presentation, and resize recovery. It checks
that valid visual opacity changes commit without another draw or present and
that invalid opacity values return errors. It releases
the surface and window, confirms the final Arc releases the shared device,
and samples the process working set before GPU use, during drawing, and
after release and `memtrim`. This sample measures the smoke-test process.

Run on 100% and 150% displays where available. Confirm that the test reports
the actual window DPI on each configuration and that repeated presentation and
resize succeed. Inspect the visual opacity effect with a visible composition
window during manual desktop testing. The mixed-monitor selection and memory
checks in §4.1.5 apply when the overlay is connected.

## Milestone 3 · Step 2A

Run the one-shot capture and catalog probes on a signed-in Windows desktop.

```powershell
cargo test --locked -p pinlet-platform-windows native_capture_smoke -- --ignored --nocapture --test-threads=1
cargo test --locked -p pinlet-platform-windows native_dxgi_capture_smoke -- --ignored --nocapture --test-threads=1
$env:PINLET_FORCE_GDI = '1'
cargo test --locked -p pinlet-platform-windows native_capture_smoke -- --ignored --nocapture --test-threads=1
Remove-Item Env:PINLET_FORCE_GDI
```

- The HAL probe checks one packed, opaque BGRA8 frame per monitor, a region
  away from the monitor origin, invalid-region errors, simulated timeout
  fallback, and window catalog metadata. The forced run exercises GDI for
  both full-screen and region capture.
- The DXGI-only probe requires an unrotated primary monitor connected to the
  shared D3D11 device's adapter. Use the normal interactive desktop if the
  test sandbox denies access to Desktop Duplication. The GPU smoke test also
  compares region readback against known rendered pixels.
- Repeat the HAL probe on a single 100% display, dual 100%/150% displays with
  the secondary to the right, left, and above, and dual 125%/175% displays.
  Verify capture dimensions against physical monitor bounds. Rotate the
  secondary 90° to exercise automatic GDI fallback. Change scaling and
  disconnect a display between runs to check fresh monitor enumeration.
- For catalog review, use overlapping windows from another process to
  verify top-to-bottom order and visible bounds. Exercise minimized,
  cloaked, and tool windows, including a tool window with WS_EX_APPWINDOW.
  Verify that shell windows and Pinlet-owned windows are excluded.

## Milestone 3 · Step 2B

The workspace tests check DIBV5 row order, RGB-only PNG, movable allocation
ownership, export encoding, completion events, and preservation of existing
files during concurrent exports.

```powershell
cargo test --locked -p pinlet-app native_export_worker_idle -- --ignored --nocapture --test-threads=1
```

The idle probe checks that the thread exits after ten seconds and starts
again on the next export. It writes its fixtures under the test temp directory.

Run the clipboard probe on a Windows VM or a disposable clipboard session.
It replaces that session's clipboard with a 2 × 2 fixture and reads both
published formats back in one open session.

```powershell
cargo test --locked -p pinlet-platform-windows native_clipboard_smoke -- --ignored --nocapture --test-threads=1
```

Paste into Paint, Word and a chat application to verify the fixture's row
order, color channels and opacity.

## Milestone 3 · Step 2C

Use the Release build on a signed-in Windows desktop. For a disposable
profile, copy the executable under the workspace's target directory and
create an empty pinlet.portable beside the copy before starting it.

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
cargo test --locked -p pinlet-platform-windows native_selection_smoke -- --ignored --nocapture --test-threads=1
```

- Press the configured selection hotkey. Every monitor dims by 45%.
  Move across monitors and check the crosshair and HUD on the monitor
  under the pointer. At edges, check the independent horizontal and
  vertical flips. The hint disappears when the first drag starts.
- Drag in both directions and across a monitor boundary. The lit crop
  and theme border stay within the starting monitor. Release with either
  side below 8 px and confirm that the overlay stays open for another drag.
  Release an 8 × 8 px crop and confirm it completes.
- Change content underneath after the desktop is frozen. Ctrl-release
  must copy the original crop and Shift-release must save it to the
  configured directory. With the installed profile and default settings,
  that is Pictures\Pinlet. Ctrl+Shift does both. Compare a saved PNG
  against the same static target from Snipping Tool and paste the clipboard
  image into Paint, Word and a chat app. An unmodified release shows the
  M4 notice.
- Exercise right click, Esc on a focused overlay, the temporary global
  Esc registration, a second press of the selection hotkey, and focus
  loss after 300 ms. Confirm that each cancellation releases all overlay
  windows. Test quitting with an active selection and verify no overlay
  window survives.
- On a dual-1440p VM, check the logged "Selection overlay shown" duration
  against 150 ms. On real hardware the stretch target is 80 ms. Compare
  the Private Working Set before the hotkey with the value within 2 s
  after cancellation. The expected difference is at most 3 MB.

### §4.1.5 DPI and topology matrix

For each M3 case, compare the HUD's physical dimensions and coordinates
with the pixels in the saved crop. For example, a 300 × 200 DIP selection
at 150% gives approximately 450 × 300 px.

| Configuration | M3 check | Pinned-widget check for M4 |
| --- | --- | --- |
| Single display at 100% | Screen edges, HUD flips and crop alignment | Compare the pinned window against the source |
| 100% primary, 150% secondary on the right | Per-window DPI and single-monitor drag clamping | Compare pin alignment on both displays |
| Secondary on the left | Negative X in the HUD and exact saved pixels | Flicker-compare a pin on the left display |
| Secondary above primary | Negative Y in the HUD and exact saved pixels | Flicker-compare a pin on the upper display |
| 125% and 175% | Fractional-DPI HUD, crosshair and crop alignment | Compare pin alignment on both displays |
| Secondary rotated 90° | GDI fallback and portrait orientation | Compare the pinned window against the rotated source |
| Change scale while active | Cancel stale selection and capture at the new DPI | Keep the pinned window's physical size |
| Unplug the secondary | Cancel stale selection and capture the new topology | Move the pinned window onto a visible display |

## Milestone 4 · Step 1

Run the native window probes on a signed-in Windows desktop with D3D11
hardware. They create and close synthetic composition windows.

```powershell
$env:PINLET_FORCE_GDI = '1'
cargo test --locked -p pinlet-platform-windows native_widget_ -- --ignored --nocapture --test-threads=1
Remove-Item Env:PINLET_FORCE_GDI
```

- The message probe checks exact placement at negative X and Y, an
  8 × 8 px pin, all eight edge and corner hit codes, centered and anchored
  aspect resizing, Shift, minimum track size, DPI message handling,
  wheel accumulation, reset, move and resize events, and destruction.
- The compositor probe runs on each connected display. It compares
  11,520 interior pixels of a generated image, checks the corner and the
  one-pixel hover edge, then exercises opacity, capture exclusion,
  click-through, and restoration with both layered and region paths.
  The command selects BitBlt for the pixel comparison. The probe forces
  the region path to check it on systems where the layered path works.
  [Click-through ADR](adr/0005-clickthrough.md)
- Repeat the probes at 100%, 125%, and 150%, including a secondary
  display to the left, and on Windows 10 version 2004 and Windows 11.
  A simulated DPI notification verifies that the suggested rectangle is
  ignored. Check the physical transition with the Release build below.

## Milestone 4 · Step 2

Build Release and start a disposable portable profile. Copy the executable
to a fresh directory and put an empty `pinlet.portable` file beside it.
Close any other Pinlet instance before launching the copy.

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
```

### Pixel alignment and DPI

1. Display a static pattern with single-pixel horizontal and vertical edges.
   Pin a region with an ordinary release. Move the pointer off the widget
   and leave the opacity at 100%. Compare the selected physical rectangle
   with the widget's physical bounds.
2. Magnify the pattern 8× and switch the widget off and on with the
   visibility hotkey. Look for any jump at the edges of the pattern.
   Run the native pixel probe above at 100%, 125%, and 150% scaling to
   quantify the difference. The synthetic fixture expects zero changed
   interior pixels and checks the rounded corners separately.
3. Repeat with a monitor positioned to the left. Drag the widget from a
   100% screen to a 150% screen and compare its physical dimensions
   before and after. Exercise the remaining topology cases in §4.1.5.
   Verify that a widget remains reachable after disconnecting its display.

### Resize stress

1. Pin a detailed image. Record the Pinlet process's `PrivateMemorySize64`
   with `Get-Process`. Use an external camera at 60 fps or higher aimed at
   the display. The Release widget's capture affinity excludes it from
   desktop recording software.
2. Resize continuously for 60 seconds and exercise all four edges and
   four corners. Hold and release Shift during several drags. Include
   one drag to the minimum size and one Ctrl+wheel zoom followed by a
   double-click reset.
3. Review the recording frame by frame for blank or background flashes.
   The detailed content should remain visible throughout. Recheck private
   bytes after returning to the starting dimensions and letting the widget
   settle. The change should stay within ±2 MB.

### Menu, tray, and disk state

- Use right-click to toggle topmost and lock, choose all five opacity
  presets, and reset size. Wheel downward and upward through 200 notches
  and check the 20% and 100% bounds. Copy to the clipboard and verify
  CF_DIBV5 and PNG or paste into Paint. Save as a file using the configured
  export directory and format. The exported dimensions and pixels should
  match the original crop even while the widget is resized or translucent.
- Use the tray list to hide, show, and close individual widgets. Toggle
  visibility and click-through for all widgets with the registered hotkeys.
  Click through to another app and recover interaction from the hotkey or
  tray. Check that a drag preserves focus in the previous app and that
  widgets stay out of Alt-Tab and the taskbar.
- Edit placement, opacity, visibility, or click-through. Compare
  `data\state.json` after the 500 ms debounce with the new widget state.
  Check that `data\cache\snapshots\<id>.png` exists for the pinned crop.
  Close the widget and check that its row and snapshot index entry disappear.
  Pin again and quit within the debounce to check the pending write flush.
- Pin five snapshots and check that the process's private working set
  stays at or under 55 MB under the architecture's review conditions.

## Milestone 5 · Step 1

Run the scheduler tests and workspace checks from a stable Rust/MSVC shell.

```powershell
cargo xtask check
cargo test --locked -p pinlet-platform-windows capture::notify::tests -- --nocapture
cargo check --locked --workspace --all-targets --target x86_64-unknown-linux-gnu
```

The capture tests use an injected clock to check the notification trailing
edge, coalescing, failed-post retry, pause/resume, manual refresh, and the
five-fps GDI ceiling. Dirty and move rectangle tests check monitor-local
half-open bounds, including both the source and destination of a move. The
worker stores crop-sized `FrameTexture`s and sends only the stream ID through
`WM_APP_FRAME`.

## Milestone 5 · Step 2

### Native capture and presentation probes

Run on a signed-in Windows desktop. Unset `PINLET_FORCE_GDI` before the
DXGI probe. The GDI probe selects its backend through the capture preference.

```powershell
cargo test --locked -p pinlet-platform-windows native_live_ -- --ignored --nocapture --test-threads=1
```

- The probes create a synthetic color source and place a differently sized
  Pinlet widget over part of it. They compare the full crop against each
  requested color through the widget's bound texture and check a compositor
  pixel on screen before and after capture.
- The DXGI probe counts actual GPU crop copies. It tests pause, refresh while
  paused, freezing, and one shared worker for two subscribers. It checks
  that the worker stays alive during grace and exits after the last stop.
- The GDI probe compares the crop across two manual refreshes. The injected
  clock test checks the 5 fps ceiling including a manual request.
- The device probe posts a simulated rebuild request with a real D3D11
  device, replaces the widget surface, restores cached pixels, and binds
  another live frame. A late cache read must leave that frame in place.
- The ordinary workspace tests send synthetic `WM_POWERBROADCAST` and
  `WM_WTSSESSION_CHANGE` to the hidden broadcast window. They check that an
  automatic resume and an unlock both route to capture restart.

If `DuplicateOutput` returns `E_ACCESSDENIED` in the tool sandbox, run the
probe with ordinary desktop permissions. The DXGI test requires direct
evidence of GPU crop copies.

All three native probes passed on Windows 11 build 26300 with one 2560 × 1600
display at 144 DPI. The DXGI worker exited about 2.02 s after its last stop.
The isolated Release probe also passed the pin, menu, export, and quit checks,
with simulated resume and unlock messages. Physical recovery, multi-monitor
behavior, and the performance budgets remain in the desktop review below.

### Release desktop review

Use a disposable portable copy and pin a changing local source such as a
clock. Move the widget over its own source, then to a second display. The
clock should keep updating from the underlying pixels.

- Verify that ordinary selection creates a Live region. Pause it, change
  the source, and use **Refresh now** once. Resume, switch to Snapshot,
  change the source again, and switch back to Live. Repeat with
  `widget.live_refresh = "manual"`. Check that the exported crop keeps its
  original size while the widget is resized. Open **Save as…** over the
  source and verify that the export contains the live crop from before the
  popup opened.
- Observe three widgets on one monitor in Process Explorer. Look for
  one `pinlet-dup-*` thread and its exit about two seconds after the final
  stop. Quit from the tray with an active stream.
- Sleep and wake the machine, lock and unlock the session, and enter and
  exit the UAC or Ctrl+Alt+Del desktop. Confirm that live capture resumes
  and its recovery badge clears when access returns. Check physical
  Windows 10 2004 and Windows 11 configurations.
- Check a secondary display with negative coordinates and mixed DPI, then
  disconnect it while a widget is active. Check the new source and widget
  placement. Repeat on a rotated output and an RDP session to exercise GDI.
- On the M5 reference hardware, measure static CPU, animated CPU and GPU for
  one 600 × 400 region at 10 fps, and private working set for three widgets.
  Compare with the M5 thresholds in the architecture. Use the dirty rectangle
  scheduler tests for exact intersections and review the native copy rate
  with activity confined outside the source on the target display.

Measured results and pending hardware checks are recorded in unpublished
internal M5 milestone test notes.

## Milestone 6 · Step 3

### Automated checks

Run the workspace checks and build the Release binary with stable Rust and
MSVC. Run the native probes on a signed-in Windows desktop with permissions
for `RegisterHotKey`, shell dialogs, and DirectComposition.

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask check
cargo check --locked --workspace --all-targets --target x86_64-unknown-linux-gnu
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app --target-dir target/pinlet-verification/m6-build
cargo test --locked -p pinlet-platform-windows native_ui_ -- --ignored --nocapture --test-threads=1
```

The native tests probe the backdrop through a synthetic stripe pattern,
force the solid settings path, and check settings hit zones, a simulated
DPI resize, hotkey conflicts and the final GPU reference. Splash tests log
submission intervals, total duration and click/Escape skip time. The
submission interval check excludes the first two intervals as startup.
A passing run needs at least 95% of the remaining intervals within ±2 ms of
the display period, a total duration within 50 ms of the configured value,
and dismissal within 150 ms.

### Isolated Release run

The local probe uses a Release build from the same source with separate
single-instance, hidden-window and test registry names. It copies that
build into a disposable portable directory and sends messages to its own
process. Run the probe with ordinary desktop permissions when the local
fixture and script are present (fixture and rebuild details are in unpublished
internal M6 milestone test notes).

```powershell
& .\target\pinlet-verification\m6-step3-native-shell.ps1 -ExePath .\target\pinlet-verification\m6-probe-build\x86_64-pc-windows-msvc\release\pinlet.exe
```

On Windows 11 build 26300 with one 2560 × 1600 display at 144 DPI and 165 Hz:

| Check | Result |
| --- | --- |
| Tray callback and configuration | Synthetic v4 callbacks created and destroyed the Settings HWND. Both splash-toggle values appeared in `config.toml` after 543 ms and 528 ms with Settings visible and the process running. |
| Native settings and launch at login | F21 was rejected in the conflict fixture. In Release, F22 registered and persisted. Launch at login set and removed the expected command in the isolated registry key. |
| Save folder | Cancel left `save_dir` unset. Selecting a disposable directory wrote its full path while Settings stayed open. |
| Active widgets | A new live widget picked up the 58% default opacity. Hide, show, lock, unlock, click-through on and off, close, and close all took effect on the fixture widgets. Close all left empty widget and snapshot lists in `state.json`. |
| Private working set | 1,748,992 B before opening Settings, 1,888,256 B about 1.7 s after closing, and 1,228,800 B about 1.75 s after splash. Both samples are within the 3 MB budget. |
| Splash | 1,300.58 ms, 215 submitted frames, and 210/212 steady intervals within ±2 ms. Click and Esc took 120.24 ms and 120.55 ms. Release skipped the splash with `--autostart`. |
| Backdrop | DWM returned type 3. The synthetic underlay retained broad luminance variation and lost the narrow stripes. The forced solid path and teardown passed on the Windows 11 host. |

[Release desktop log](../target/pinlet-verification/m6-step3-final-native-shell.log) ·
[Native UI log](../target/pinlet-verification/m6-step3-final-native-ui.log) ·
[Backdrop decision](adr/0006-backdrop.md)

### Desktop and VM review

- On Windows 10 version 2004, verify the 96% rounded solid surface and
  one-pixel border. On Windows 11 22H2 or later, verify visible acrylic
  over a varied background. Use a 60 Hz VM for the frame-time and memory
  budgets. Repeat the checks at 100% and 150% scaling and drag between
  displays to verify the settings layout and text.
- Use the actual Explorer tray icon to open and close Settings, including
  from the notification overflow. Exercise the custom close button, title
  drag, keyboard navigation, hotkey capture Esc and Backspace, and the
  About tray entry. Review the About URL after repository metadata is set.
- Switch Windows app light/dark mode and system animation preferences
  while Settings is open. Check that System follows both changes and
  explicit app preferences take effect immediately.
- Reuse the M5 desktop review for physical sleep, lock, display removal
  and multi-monitor capture when the matching hardware is available.

## Milestone 7 · Step 1

Run the native test in a signed-in Windows 11 desktop session with an
unobstructed synthetic fixture area. The test uses the system borderless
permission and checks the capture session before its first frame.

```powershell
cargo test --locked -p pinlet-platform-windows native_wgc_calibration_lifecycle_and_occlusion -- --ignored --nocapture --test-threads=1
```

The test compares `ContentSize` with both Win32 bounds, checks the RGB crop
against a two-color screen reference, then exercises updates under
occlusion, manual refresh of static content, minimize, restore, frame-pool
resize, and source close. [Calibration rules and local measurements](adr/0007-wgc-calibration.md)

For a foreground window of your choice, run the diagnostic with inherited
or redirected stdout. It prints the DPI, both window rectangles, the item
size, the actual frame size, and the calibrated visible crop.

```powershell
Start-Process -FilePath .\target\debug\pinlet.exe -ArgumentList '--selftest-wgc-calibration' -WindowStyle Hidden -RedirectStandardOutput .\target\wgc-calibration.log -Wait
```

The final Windows MSVC Release diagnostic exited successfully at 144 DPI
and reported a 2146 × 1520 px frame matching the foreground window's DWM
bounds. In a separate portable Release fixture, startup reported the
borderless capability, the ordinary selection path pinned the synthetic
source as a window-bound widget, and closing the source removed the widget
with `on_source_closed = "close"`. The fixture reserves its own instance
mutex, hidden-window classes, and test registry name. [Release diagnostic](../target/pinlet-verification/m7-step1-cli.stdout) · [Portable Release probe](../target/pinlet-verification/m7-step1-release-smoke.log)

- On Windows 11, pin a region inside an ordinary window with **Prefer
  window capture** enabled. Observe the source while pinning and moving an
  occluder over it. Minimize and restore the target and then close it under
  both source-close policies. Under **Keep widget**, check the dimmed last
  frame and badge.
- On Windows 10, verify the build gate keeps the capture in Screen Region.
  On Windows 11, check startup with borderless permission denied and
  repeat at 100% and 150% DPI, including on a secondary display. Check the
  combined private working set budget with three window-bound widgets.

## Milestone 7 · Step 2

### Restart and cache recovery

Use a disposable portable copy for tests that edit `data\state.json` or
`data\cache\snapshots`. In an installed session, state is under
`%APPDATA%\Pinlet` and the PNG cache is under `%LOCALAPPDATA%\Pinlet\cache`.

1. Turn on **Restore widgets on start**. Pin one snapshot, one live screen
   region, and one live window crop. Move a live widget away from its capture
   source and change its opacity. Quit normally so the saved state is flushed.
2. Restart the captured application, leaving a visible top-level window with
   a title containing the saved `title_hint`. Change its case or add a prefix
   to exercise the substring match. Start Pinlet with `--no-splash`, then
   repeat with the splash enabled. The widgets should keep their saved frames,
   sizes and opacity while those frames still fit. Cover the rebound source
   and verify that the live widget updates. Under the **Close widget** policy,
   closing the rebound source should remove the live window widget.
3. Repeat from the original saved file with the source closed. Verify that the
   live widget mirrors `fallback_region`, using its own saved widget position.
   Repeat on a Windows 10 VM or with borderless permission denied to exercise
   the same fallback when the source window is present.
4. Save several snapshot entries. In the disposable copy, remove one PNG and
   truncate another. Retain a valid PNG and remove its ID from the state index.
   Verify that the valid snapshot restores and the log identifies the skipped
   widgets. Close the only restored widget in a single-snapshot fixture and
   check that `widgets` becomes empty before exit. Turn off startup restoration
   and restart from an intact saved session to verify that no widgets open.

### Display topology and rotation

1. Use a secondary monitor to the left of or above the primary. Put a live
   region on it, drag its widget elsewhere and leave a snapshot on the
   secondary. Start a selection and disconnect the secondary. Verify that
   selection cancels, the snapshot becomes fully reachable, and the live
   stream remaps from the source rectangle to a surviving display. Pause a
   widget before disconnecting and verify that the pause survives remapping.
2. Reconnect the monitor and repeat with 100% and 150% scaling. Change scaling
   while widgets are pinned. Check that geometry still uses signed physical
   pixels and compare the selection, widget, and source positions with the
   [DPI test matrix](#415-dpi-and-topology-matrix).
3. Rotate the secondary by 90°, 180°, then 270° with the capture backend set
   to Auto. Use text or distinct corner colors. Verify correct orientation in
   both the selection freeze-frame and the live screen-region widget. Change
   rotation with a selection open and check that it closes even when the
   dimensions stay the same. Return to landscape and verify live capture
   recovers.

The workspace tests cover schema migration, partial JSON recovery, truncated
PNG rejection, case-insensitive title lookup, monitor-ID remapping, pause,
and the identity-only duplication policy. The isolated Windows 11 Release
probe passed both startup paths at 144 DPI, including a restore that queued its
window stream before borderless access arrived. Native GDI live refresh and
forced-GDI freeze-frame tests also passed on that single display. Real rotation
and disconnect checks require a suitable display setup (additional step-2
records are in unpublished internal M7 milestone test notes).
