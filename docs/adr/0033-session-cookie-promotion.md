# ADR 0033 · Session-cookie checkpoint

Widgets share the Default profile under `PlatformPaths.web_profile_dir`.
The engine opens that directory on demand. Creation validates cookie
records against the destination URL and its cookie policy, writes the
accepted records, discards the payload, and then navigates. Cookie values
stay out of Pinlet state and diagnostics.

When the configured checkpoint is due, the WebView2 CookieManager
enumerates the profile's cookies asynchronously. The UI loop promotes
session cookies that match a saved clip. Host-only cookies require an
exact match. Domain cookies require a full DNS label suffix. The
checkpoint copies the WebView2 cookie and sets the expiration to
`now + ttl`, preserving Secure, HttpOnly, and SameSite flags.

The last closed controller stays available for the shutdown checkpoint.
The checkpoint has a two-second deadline, including inside the quit
deadline. A zero TTL disables the checkpoint. Site clearing through the
M10 host removes cookies for the requested domain. WebView2's time-range
browsing-data API acts across the profile, so the site action only uses
domain-scoped cookie deletion.
