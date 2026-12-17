# ADR 0040 — Global capture exclusion

Store the preference in `[general]` and default it to true for existing
configurations. The reducer emits a window update and queues the config
write on the existing I/O worker immediately. The new snapshot supersedes
any still-debounced config save.

Pinlet's visible top-level window classes opt in through the Win32 window
factory. The UI thread applies the current affinity before showing a window
and updates all registered windows when the preference changes. Weak
references to the window lifecycle slots avoid extending window ownership.
Win32 destruction clears the handle before it can be reused. A failed
affinity update is logged and the remaining windows are still updated.

Click-through style changes reapply the active preference. The desktop
and web selection windows and splash use the same setting. Windows owns the
capture behavior for its system dialogs and message-only windows do not
participate in screen capture.
