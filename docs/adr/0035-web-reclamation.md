# ADR 0035 · WebView2 in-process reclamation

On the Windows 11 build 26300 test desktop with WebView2 Runtime
158.0.4370.61, the first three-widget cycle reached
`BrowserProcessExited` and zero WebView2 descendants within 10 seconds
of closing the last widget. Private working set returned within budget.
The sample at 15 seconds had 10 threads and 316 handles against a
four-thread, 171-handle baseline. `EmbeddedBrowserWebView.dll`
remained loaded. G-MEM-3 failed.

A second test called `CoFreeUnusedLibrariesEx` after closing
controllers and releasing their publisher. At 15 seconds it still
observed 10 threads, 314 handles, and the loaded module. The host uses
the documented controller close and environment exit sequence.
[WebView2 process-exit guidance](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-related-events)

A separate build detached `RootVisualTarget` and committed the visual
before closing each controller. At 15 seconds the three cycles still
had 9–10 threads and 318–326 handles. The default Release uses the
documented controller close sequence.

The §1.7 and §7.6 limits apply to every measured cycle. D30's
`pinlet.exe --web-host` design is contingent on G-MEM-2 failure
attributable to the in-process runtime. The observed G-MEM-3 miss
requires review of the resource residue before accepting M10.
[Spike evidence](0037-web-spikes.md)

The full Release test ran 20 cycles in one Pinlet process. Each exit
event arrived 3,182–3,250 ms after the last close, including the
three-second grace period. At 15 seconds private working set ranged
from 1,089,536 to 2,064,384 bytes. Threads ranged from 7 to 11 and
handles rose from 316 to 392. The pre-web baseline was 1,753,088
bytes, four threads and 171 handles.

Two samples of the same process after teardown identified a live
thread starting in `EmbeddedBrowserWebView.dll`. Between the
368-handle and 378-handle samples, Process handles rose by four
and Section handles rose by three. These samples establish
in-process residue after browser exit. Exact ownership of all
retained handles was unverified.

The two comparison runs are in `m10-web-cycle-com-release.json` and
`m10-web-detach-trial.json` under `target/pinlet-verification/`.
