# ADR 0023 · Idle capture initialization and measurements

The Windows 11 Release tray process held eight threads after its eager
borderless capture access request. On the same desktop, the STA-only control
held four threads. Removing the startup support query and using a separate
STA for the access request both left the eager path at eight threads.

Keep the UI thread's existing STA initialization. Queue the one-time
borderless access request before `Boot` when a restored widget has a matching
window. In a fresh session, queue the request on the first selection with
**Prefer window capture** enabled. The existing capability gate continues to
use Screen Region while access is pending. A restored Window subscription
continues to wait for the access result. Opening Settings alone leaves the
probe dormant.

The performance script creates fresh portable profiles and samples their
owned processes. The local Release bench uses the same source, toolchain,
and profile as the public executable. It substitutes the single-instance and
hidden-window names and the autostart registry path so it can run alongside an
existing Pinlet session. Use the untouched Release artifact for file size,
PE imports and dependency audit. [Performance evidence](../perf/README.md)

The runtime logging path uses the CLI's `LevelFilter`. The unused subscriber
`env-filter` feature and unused `Win32_UI_Shell_Common` projection were
removed. The build uses a subset of the Windows feature allow-list and
follows the established capture interfaces.
