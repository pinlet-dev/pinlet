# ADR 0013 · M2 bootstrap and persistence

- A launch checks the Windows build before creating the primary shell. User32
  DPI exports are loaded at runtime so missing exports on early Windows 10
  builds can reach the minimum-build dialog. `--quit` posts to the existing
  instance and exits successfully if there is no instance to notify.
- The primary alone opens configuration and log files. A file marker
  `pinlet.portable` redirects config, cache, logs, and Pictures beneath the
  executable's `data` directory. The registry is authoritative when reading
  launch-at-login status. Startup reads it without rewriting the Run value.
  A failed user toggle restores the prior checkbox and config value.
  [Microsoft's Run key documentation](https://learn.microsoft.com/en-us/windows/win32/setupapi/run-and-runonce-registry-keys)
- Versioned configuration loads through the core store. A failed load uses
  session defaults and disables writes for that session to protect unreadable
  or newer-schema data. Normal changes replace the pending snapshot and
  restart a 500 ms deadline. A single background write can be in flight.
  Its completion wakes the UI. Quit waits for it and flushes the latest pending
  snapshot. Without pending work, the native loop keeps its infinite wait.
- Routine file logging uses a bounded queue. Log records and config saves
  share one worker that starts on demand and exits after one idle second.
  The panic hook writes and flushes the fatal record and forced backtrace
  directly before attempting tray cleanup. Settings and splash presentation
  stay deferred. A splash request completes immediately so the controller can
  enter Running.
