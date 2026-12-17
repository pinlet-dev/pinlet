# ADR 0019 · M4 widget commands and persistence

- The widget procedure records a signed screen anchor. The outer UI loop
  opens the native popup after the callback returns so the menu's modal loop
  can dispatch window messages. The menu emits a widget action and displays
  the registered click-through shortcut. When a shortcut is unavailable the
  widget menu directs the user to the tray.
  [Win32 context menu messages](https://learn.microsoft.com/en-us/windows/win32/menurc/wm-contextmenu) ·
  [Win32 popup tracking](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-trackpopupmenuex)
- §3.5 adds `WidgetAction::SetOpacityPercent(u8)` for absolute presets.
  The reducer converts the percentage through `Opacity`. Wheel increments
  and preset commands use the same compositor patch. The three live controls
  report M5 availability while the Windows app operates in snapshot mode.
- Window creation keeps the selection's shared GPU device alive through the
  handoff. The native window owns the crop-sized texture for both rendering
  and export. A failed creation returns to the reducer for rollback before
  tray or persistence commands for the optimistic widget can run.
- Snapshot PNG publication and debounced state writes share the export IO
  queue. PNGs are published once without replacing existing files. A state
  write indexes successfully published PNGs belonging to its widget list.
  The allocator starts after the greatest cached widget ID. Closing a
  widget removes it from the state and keeps its PNG. An idle session
  preserves the earlier state file until it has its first widget change.
- Quit drains accepted file writes, including a pending state save. M7 owns
  loading the saved list and restoring cached images on startup.
