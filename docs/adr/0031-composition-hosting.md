# ADR 0031 · Web widget composition hosting

M10 creates a separate `PinletWebWidget` HWND and gives WebView2 a
DirectComposition visual through `ICoreWebView2CompositionController`.
The shared D3D11 device backs the transparent chrome swap chain.
The root visual applies widget opacity over both the clipped page and
the chrome. Pin mode receives input at the parent HWND and uses the v1
hit test, aspect math, capture affinity, and click-through fallback.

The first web request initializes COM on the UI STA when needed.
WebView2 completions put their COM payloads in STA-owned slots and
wake the main loop with `AppEvent::Web` through `EventSink`. Event
handlers hold weak references. The host removes its tokens in reverse
registration order before closing the controller.

Closing the final widget hides its window and releases its lease. The
engine temporarily retains the controller through the grace period so
a new widget can attach in the same browser process. After the last
controller closes, teardown retains the environment that publishes
`BrowserProcessExited` through the bounded exit wait. It removes that
token and releases the environment, graphics and STA guard before
trimming. On app quit, the regular message loop services this sequence
under one two-second deadline. [WebView2 environment exit contract](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2environment5)

The earlier [M9 core contracts](0031-m9-core-contracts.md) record shares
the number 0031. Both filenames follow their milestone deliverables.
