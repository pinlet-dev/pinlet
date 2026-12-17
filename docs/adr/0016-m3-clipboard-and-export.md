# ADR 0016 · M3 clipboard and file export

- The hidden top-level shell window owns each clipboard copy. Prepare both
  movable memory blocks before opening the clipboard, then publish CF_DIBV5
  and registered PNG in one session. If PNG publication fails after DIBV5
  succeeds, clear the partial copy before closing. Windows owns each block
  after successful publication.
  [Microsoft's clipboard ownership rules](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setclipboarddata)
- The clipboard bitmap is bottom-up sRGB with RGB masks and no alpha mask.
  The unused high byte is opaque for readers that use it. Clipboard PNG is
  RGB8. File PNG still preserves source alpha and JPEG discards it.
- The synchronous clipboard HAL prepares its payload before opening the
  clipboard. File encoding and writes run on the shared lazy Pinlet IO
  thread. A thread that handles an export exits after ten idle seconds.
  Log and configuration work on a thread that has handled no exports retains
  the one-second idle timeout. Normal shutdown drains accepted exports.
- The caller supplies the unchanged ExportRequest and its resolved CPU
  image. The worker sends the request ID and outcome through EventSink.
  The Windows sink queues the event and wakes the UI thread. The selection
  executor can pass its frozen crop to this entry when the overlay is wired.
- File exports use the platform Pictures default or the request's directory.
  Encode first, then create the directory, write and sync an exclusive
  same-directory temporary file, and rename it without replacing existing
  files. A name collision tries a numeric suffix such as "-2".
  [Microsoft's MoveFileEx flags](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw)
