# ADR 0038 — Pinlet language preferences

Settings store the selected language in the existing schema 2 TOML. The
language names in the dropdown use their own spelling so users can find an
option from any current locale. Windows supplies the user's regional tag at
shell startup. The pure controller receives the resolved system language and
uses it alongside the preference to render notifications.

Language edits reuse the current config writeback and tray and settings
commands. The native UI thread keeps the effective preference available to
its windows and redraws the open settings window and web picker. Menus read
the current preference each time they open. Settings controls retain their
values, focus, and in-progress interactions.

The shared WebView2 language is an environment creation option. The existing
environment drains on its regular lifecycle so a language change preserves
open pages, cookies, and active form input. Explicit selections take effect
for WebView2 when the next environment starts. The System selection leaves
WebView2's language choice to the runtime.
