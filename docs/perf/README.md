# Windows performance measurements

The [2026-12-06 record](2026-12-06.json) contains raw samples, budget checks,
the idle thread comparison, and the MSVC binary audit for M8 Step 1.

## Results

Windows 11 build 26300, single 2560 × 1600 display, 144 DPI. For the steady
live scenarios, the record keeps the larger observed private working set from
two passes of the same benchmark executable.

| Phase | Peak private working set | Comparison |
| --- | ---: | --- |
| Cold tray, zero widgets | 1.67 MiB | ≤ 12 MiB. Four threads, with 0 ms CPU time added over the sample window. |
| One live region | 15.43 MiB | ≤ 45 MiB |
| Three live regions | 18.33 MiB | ≤ 65 MiB |
| Three WGC widgets | 18.21 MiB | ≤ 70 MiB |
| Settings open | 16.71 MiB | +15.04 MiB from its same-process baseline, within +25 MiB |
| Settings closed for 10 seconds | 0.81 MiB | −0.86 MiB from baseline, within +3 MiB. Six threads were still present. |
| Settings closed for 40 seconds | 1.26 MiB | Warm idle still counted six threads against the four-thread target. The sampled CPU delta was zero. |
| Splash visible | 17.92 MiB | +16.25 MiB against cold tray, within +25 MiB |

The release executable is 1,551,872 bytes against the 3,500,000-byte ceiling.
The M7 baseline was 1,549,312 bytes. PE headers attribute the 2,560-byte increase
to the code section. Removing the unused logging-filter and Windows Shell
features reduced the runtime dependency graph. `cargo bloat` attributed the
largest estimated code groups to `std`, `pinlet_platform_windows` and
`pinlet_core`.

The PE import listing contained no networking DLLs, including `ws2_32.dll`,
`winhttp.dll` and `wininet.dll`. The normal Cargo dependency tree contained no
networking crates. Dynamic lookup in Pinlet resolves DPI functions from
`user32.dll`. The About links use the Windows shell to open the user's browser.

The idle-thread comparison isolated the eager borderless access request.
Deferring it reduced cold tray startup from eight threads to four. The Release
replay exercised on-demand access on the first selection and window rebinding
with and without the splash. [ADR 0023](../adr/0023-m8-idle-performance.md)

A separate before/after thread inventory found the original four threads and
two additional waiting threads after Settings closed. Their start addresses
resolved to `CRYPT32.dll` and `ntdll.dll`. The 40-second warm-idle sample still
exceeded the thread target. [Windows thread start-address query](https://learn.microsoft.com/en-us/windows/win32/api/winternl/nf-winternl-ntqueryinformationthread)

## Measurement method

- Private working set comes from `PROCESS_MEMORY_COUNTERS_EX2`, with the
  PerfProc process counter available for older Windows builds. The report
  includes private commit, total working set, threads, handles, USER and GDI
  objects, and cumulative CPU time. [Microsoft counter definitions](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2)
- Each scenario uses a fresh portable `data` directory. The idle sample has
  zero widgets. Settings is sampled before opening, while the window is open,
  and after closing it in the same process. Splash samples cover the interval
  while its HWND is visible.
- The live scenarios restore 800 × 500 physical-pixel crops at 10 fps. Test
  source windows repaint every 250 ms. The benchmark verifies that each WGC
  widget follows the close of its own source. Desktop Duplication is checked
  with its native crop test on the same display, together with the live-region
  workload and its fallback diagnostics.
- Steady phases settle for 10 seconds, then take eight readings 500 ms apart.
  Settings-open sampling starts when its HWND appears and uses a 125 ms interval.
  The reported private working set and thread count are each the largest seen
  during the sampled phase. CPU is the change in cumulative process time across
  the same samples. Memory budgets use MiB and the executable ceiling uses
  3,500,000 bytes.

## Reproduce

Run in a signed-in Windows desktop with PowerShell and a Release MSVC build.
The no-scenario invocation retains the historical single idle JSON sample.
Selecting scenarios emits the detailed schema. Use `-Verbose` to locate the
portable fixtures and progress record under `target/pinlet-perf`.

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
$pinlet = '.\target\x86_64-pc-windows-msvc\release\pinlet.exe'
$scenarios = 'Idle', 'OneLiveRegion', 'ThreeLiveRegions', 'ThreeLiveWindows', 'Settings', 'Splash'
.\scripts\measure-memory.ps1 -ExePath $pinlet -Scenario $scenarios -OutputPath .\target\pinlet-perf.json -Verbose
cargo test --locked -p pinlet-platform-windows native_live_selfcapture_dxgi -- --ignored --nocapture --test-threads=1
```

When an existing instance is running, use `-IsolatedProbe` and a separate
Release build. In a disposable source copy, substitute
`Local\Pinlet.M8Bench.SingleInstance` in `runtime/single_instance.rs`,
`PinletM8BenchHiddenWnd` and `PinletM8BenchBroadcastWnd` in
`runtime/hidden_window.rs`, and `HKCU\Software\Pinlet.M8Bench` in
`autostart.rs`. These are files in `crates/pinlet-platform-windows/src`.

For the audit, run the following using the original Release executable. Use a
separate `CARGO_TARGET_DIR` for `cargo bloat` so its symbol-enabled analysis
build is kept apart from the release artifact. The import listing covers
ordinary and delay-loaded imports. [DUMPBIN import options](https://learn.microsoft.com/en-us/cpp/build/reference/imports-dumpbin?view=msvc-170) · [cargo-bloat](https://github.com/RazrFalcon/cargo-bloat)

```powershell
dumpbin /imports $pinlet
cargo tree --locked --target x86_64-pc-windows-msvc -p pinlet-app --edges normal
cargo tree --locked --target x86_64-pc-windows-msvc -p pinlet-app --edges features -i windows@0.62.2
cargo bloat --release --target x86_64-pc-windows-msvc -p pinlet-app --bin pinlet --crates
cargo bloat --release --target x86_64-pc-windows-msvc -p pinlet-app --bin pinlet -n 30
```

The remaining release measurements include the eight-hour soak, dual-display
hotkey latency, and ETW-based splash pacing. The single-display smoke logged
212 and 215 ms inside selection startup, including 171 ms for device acquisition
in each run. For an eight-hour capture run,
select the live scenario with `-Samples 481 -IntervalMs 60000` and compare the
recorded private commit and handle counts. Windows 10 VM and mixed-DPI
hardware checks remain in the Windows acceptance matrix.
