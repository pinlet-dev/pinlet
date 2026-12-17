# ADR 0012 · M2 Windows runtime shell

- `PinletHiddenWnd` is a message-only window for hotkeys, wakes, tray
  callbacks, and instance handoff. An invisible top-level tool window receives
  broadcasts and owns the native tray menu. The loop routes both windows'
  notifications after dispatch. This allows the tray menu's modal loop to
  run with the window procedure's mutable state released.
  [Microsoft window features](https://learn.microsoft.com/en-us/windows/win32/winmsg/window-features)
  [Microsoft taskbar notifications](https://learn.microsoft.com/en-us/windows/win32/shell/taskbar#taskbar-creation-notification)
- The primary holds the session-local named mutex handle through window teardown.
  A secondary retries briefly during startup and retries acquisition if the original
  disappears before the message can be posted. The activation request contains
  no pointer or other process-local payload.
- Left-click notifications within the system double-click interval count as one
  gesture, with the first activation delivered immediately. Balloon tips are
  limited to one successful shell submission per kind and cause per session.
  Export paths share the same export-success cause.
- The shell exposes the services used in this step to the app's controller and
  command executor. The app boots with in-memory default configuration and
  takes the no-splash path. A tray-icon activation toggles the controller's
  settings state. A menu Settings request or another launch uses the open-or-focus
  command. The executor reports the pending Settings UI and other deferred work
  through diagnostics. A selection request shows the M3 placeholder notification
  and returns the controller to idle.
