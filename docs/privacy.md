# Privacy

Pinlet's executable uses local Windows APIs for screen capture, input and
the browser companion. Pinlet ships without telemetry. The web picker and
web widgets load the pages you choose using the Microsoft Edge WebView2 Runtime.
The runtime handles the page's network requests and uses its browser settings
and site storage.

Pinlet stores widget geometry and the web addresses needed to restore clips
in `state.json`. The shared Chromium profile stores cookies, site data and the
browser cache under `%LOCALAPPDATA%\Pinlet\WebViewProfile`, or under
`data\WebViewProfile` beside a portable copy. **Settings → Web → Clear all
web data** removes data from that profile. The widget menu also offers a
site-specific action. Only the profile persists cookie values. For saved clips,
eligible session cookies can be promoted to persist for the configured lifetime.

## Browser companion

The companion is opt-in. Chrome or Edge sends the selected page address,
viewport, region, window geometry and eligible cookies to Pinlet through
Native Messaging and a local Windows pipe. The selection describes a rectangle
in CSS pixels. Page contents and browsing history stay in the browser.

The extension stores site grants locally in the browser's extension storage.
Its browser-synced preference contains the policy name. A separate browser
permission and a recorded origin grant are required before the extension
reads cookies. **All cookies** also requires an explicit site confirmation for
HttpOnly cookies. Private browser windows and partitioned cookies are excluded.
Revoke an origin in the extension options to stop later transfers. Clear its
data in Pinlet to remove copies already imported. Pinlet receives cookies in
one direction and applies them to the shared profile.

The current Windows user and SYSTEM are the pipe's permitted principals.
Pinlet checks that each connecting process runs the same executable image.
It rejects remote connections. Application diagnostics record counts and
redact cookie values and full URL paths and queries. Pinlet overwrites the
owned native request and application buffers as soon as their use ends.
[Native Messaging design](adr/0032-native-messaging-relay.md)
