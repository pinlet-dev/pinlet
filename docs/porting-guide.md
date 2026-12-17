# Porting Pinlet

Keep the application controller, configuration, selection geometry, persistence
and Web protocol validation in `pinlet-core`. Core represents windows and
widget frames in virtual-desktop physical pixels, with signed origins. It
represents page regions in CSS pixels. Implement painting through the
`pinlet-ui` Painter contract and deliver input through the platform event loop.
[Core and HAL contracts](architecture.md#chapter-3--core-domain-model-and-strongly-typed-interface-contracts)

## Web HAL

| Interface | Responsibility |
| --- | --- |
| `WebWidgetEngine` | Lazy rendering environment, one shared persistent profile, widget lease lifecycle, geometry, input modes, preview and cookies |
| `WebPicker` | Pick a CSS region, report the physical placement and optionally hand off a live controller |
| `ClipIngress` | Opt-in browser request intake, replies, host registration and integration with the platform's event loop |
| `PlatformCapabilities` | Advertise `web_widgets`, the lazy `web_runtime_version`, and `companion_ingress` to the app and settings UI |
| `PlatformPaths` | Resolve native host and web profile paths for installations and portable copies |

Use `NullWebEngine`, `NullPicker` and `NullIngress` until the corresponding
capability is available. Preserve the v1 capture traits and serialized modes.
Feed platform completions back through `AppEvent::Web` and use the core frame,
Wire v1 and Cookie validators at the ingress boundary. Keep browser-engine
objects and OS handles within the backend. The current Chrome and Edge host
is Windows-specific. [Web architecture](architecture-v2.md)
