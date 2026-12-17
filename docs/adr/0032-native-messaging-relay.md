# ADR 0032 · Native Messaging relay

M11-B uses Chromium Native Messaging with the fixed ID
`onaalioojmkcdooapgcnooifeecfpakh`. Verify the manifest key with
`cargo xtask ext-id`. The host registers in the current user's Chrome and Edge
registry stores. Enabling rewrites the manifest with the running executable
path. Disabling and uninstalling remove registration. Ordinary quit keeps
the manifest so a browser action can start the installed app.
[Chromium Native Messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging)

The app recognizes the first Chromium origin argument before DPI and
single-instance setup. The relay uses the standard library to forward opaque,
length-prefixed bytes with bounded retries and an I/O timeout. It implements
the four-byte prefix locally to keep the std-only boundary. The listener uses
the core frame codec and protocol validator. The relay connection uses
identification-only security quality of service. The tray process owns the
listener and its manual-reset `OVERLAPPED.hEvent` on the UI thread.

The local pipe creates one first instance, denies remote clients and protects
the DACL for the current user and SYSTEM. The process image path is checked
before reading. Canonicalization resolves filesystem aliases, followed by a
Windows ordinal case-insensitive comparison. The transport applies the
256 KiB JSON limit at the frame header and accepts at most one pending request.
The writer waits for the relay to consume its reply and close, with a
two-second deadline. A disconnect would otherwise discard unread reply bytes.
[Win32 overlapped pipe I/O](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-server-using-overlapped-i-o)

The foreground browser probe uses a visible renderer child whose dimensions
agree with the extension's CSS viewport and device scale. Pinlet uses the
heuristic on a miss or with `PINLET_DISABLE_PROBE=1`. The reducer still owns the
pixel placement and work-area clamp.

Site consent is collected in the extension options to keep the browser
permission request within that page's user gesture. The worker binds a
one-time selection token to the top-level tab document and verifies its URL
before handling it. The cookie permission is optional. The extension stores
consent by exact origin, including scheme and port. Re-sync applies
the stricter policy and reloads matching active documents after successful
application. The Rust cookie record wipes its owned value upon drop, including
records discarded in validation. Existing M9 cookie tests use field assignment
for their fixtures because a Rust struct with `Drop` cannot move fields through
struct update syntax. [Chromium optional permissions](https://developer.chrome.com/docs/extensions/reference/api/permissions)

Installer selection enables and registers the companion in a configuration
transaction. The opted-in installation and portable copies share the two
per-user Chromium host names. Use one registered Pinlet binary per Windows user.
