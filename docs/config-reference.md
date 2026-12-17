# Pinlet configuration

See the [v1 configuration reference](architecture.md#33-configuration-pinlet-coresrcconfig)
for existing settings and file locations. Pinlet 2 upgrades the TOML schema to 2.
Schema 1 settings keep their values and receive the defaults below.

## General settings

| Key in `[general]` | Default | Meaning |
| --- | --- | --- |
| `language` | `"System"` | Follow the Windows user locale. Overrides are `"EnUs"`, `"ZhCn"`, `"ZhTw"`, `"JaJp"`, `"KoKr"`, `"EsEs"`, `"FrFr"`, and `"DeDe"`. Unrecognized Windows locales use English. |
| `exclude_from_capture` | `true` | Hide Pinlet's windows from capture. Changing it in Settings → General takes effect on open windows and queues a config write immediately. |
| `default_always_on_top` | `true` | Keep newly created desktop widgets (`WebWidget`, `WindowMonitor`) and the built-in search/preview workbench always on top by default. Each window can still be toggled independently at runtime. |

Settings → General → Language applies to Pinlet immediately. An explicit
language also takes effect the next time Pinlet creates a WebView2
environment. To apply it to web content sooner, close the web picker and all
active web widgets, then let the WebView2 environment finish shutting down.

Turning capture exclusion off allows the system and third-party screenshot
tools to include image widgets, web widgets, and Settings. Pinlet's own
screen-region capture can include those windows as well.

## Web shortcuts

| Key in `[hotkeys]` | Default | Action |
| --- | --- | --- |
| `begin_web_selection` | `Ctrl+Alt+W` | Start the web region picker |
| `toggle_web_interactive` | `Ctrl+Alt+I` | Toggle a web widget's input mode |

Edit both bindings in Settings → Hotkeys. Pinlet checks for conflicts before
saving a binding and registering it with Windows.

The companion extension suggests Ctrl+Q for selecting a region in the
browser. Change it in `edge://extensions/shortcuts` or
`chrome://extensions/shortcuts`. The browser owns this assignment and keeps
any custom shortcut already configured there.

## Web settings

| Key in `[web]` | Default | Meaning |
| --- | --- | --- |
| `enabled` | `true` | Enable web widgets when the backend is available |
| `max_widgets` | `6` | Concurrent web widget limit, 1–12 |
| `idle_teardown_ms` | `3000` | Engine grace period, 0–60000 ms |
| `restore_mode` | `"immediate"` | Restore immediately when enabled, or use `"dormant"` |
| `interactive_after_pick` | `false` | Enter Interactive mode after a picker-created widget opens |
| `glow_hex` | `"#00E5FF"` | Interactive outline as six-digit RGB hex |
| `mute_by_default` | `true` | Mute audio in new web widgets |
| `allow_clipboard_read` | `false` | Allow a page to read the clipboard in Interactive mode |
| `session_cookie_ttl_days` | `14` | Session-cookie checkpoint lifetime, 0–365 days. Zero disables promotion |
| `cookie_checkpoint_min` | `30` | Warm-engine checkpoint interval, 0–1440 minutes. Zero disables periodic checkpoints |
| `profile_max_mb` | `1024` | Profile size warning threshold, 64–16384 MiB |
| `suspend_hidden_after_s` | `60` | Delay before suspending hidden pages, 0–86400 seconds. Zero disables suspension |
| `height_trim` | `false` | Allow reducing the layout viewport height for large clips |
| `smartscreen_checks` | `true` | Keep the web runtime's SmartScreen checks enabled |

| Key in `[web.companion]` | Default | Meaning |
| --- | --- | --- |
| `enabled` | `false` | Listen on the local companion pipe and register the Chrome and Edge host for the current user |
| `cookie_policy` | `"non_http_only"` | Desktop policy ceiling for clip creation and refresh. Use `"off"`, `"non_http_only"`, or `"all"` |
| `extension_ids` | `[]` | Additional 32-character Chromium extension IDs using letters `a`–`p`. Restart to refresh the registered origins after editing |

The extension applies its own selected policy and per-origin grant before
sending cookies. A saved clip also retains its policy ceiling at creation.
Pin it again after changing that ceiling if it needs more permissive refresh.
The companion settings and host manifest are stored beside the application
data. The manifest is under `%LOCALAPPDATA%\Pinlet\nm` for an installation
and `data\nm` in portable mode. [Privacy details](privacy.md)

## Downgrade state

Before the first write that replaces a migrated v1 state file, Pinlet
copies the original bytes to `state.json.v1.bak` in the same directory. To restore the
v1 state after downgrading, close Pinlet, move the current `state.json` aside
and copy `state.json.v1.bak` to `state.json`.
