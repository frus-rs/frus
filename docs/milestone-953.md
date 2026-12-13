# Milestone 953 — The file picker on the main line, and in the browser

## Objective

The stability audit's T-37 asks for a file and photo picker on the phones and the web.
Milestone 907 built `FilePicker` on a branch of its own that never joined the rest of the
work. It checked Android on a phone, but only compiled the web half.

This milestone brings 907 onto the main line of work and runs the web half on a phone.

## Bringing 907 in

The changelog and the shell's module list conflicted. In both, the two sides were kept: the
audio modules (902, 903) sit beside the picker's. The picker's dex is its own file
(`frus_picker.dex`), so no other dex had to be rebuilt.

## Checked in the phone's browser

A temporary probe in `frus-hello` (not committed) was built for the web and opened in the
phone's Chrome (version 159) at `http://localhost`, through `adb reverse`. Browsers only open
a file chooser after a tap, so each pick started from the counter's `+` button. The console was
read over remote debugging.

- **Several text files.** `extensions(&["txt"]).multiple()` opened a chooser that allows
  several files. Remote debugging intercepted the chooser and handed it two test files pushed to
  the phone for the purpose: one of 26 bytes and one of 405 264 bytes.
  - The pick answered both, with their names, sizes and `text/plain`. Neither has a path or
    an address, as designed for a page.
  - `read()` returned every byte of each.
  - `save_to` answered `Unsupported`, as the guide says: a page has nowhere to write.
- **Cancelling.** `images()` opened Chrome's photo chooser. Back closed it, and the pick
  answered an empty list.

On the first try, the test files were handed over from the phone's shared `Download` folder,
which Chrome may not read without the storage permission. Their names and sizes came back, but
`read()` failed with the browser's `NotReadableError`. That came from the test, not from frus:
a person's pick grants the page the file. The files were then placed in Chrome's own folder,
and the reads succeeded.

fmt, the shell's 896 tests and clippy on Linux, Android, wasm and Windows pass.

## Left open

- Android was checked on 907's own branch, not again on this line. The merge touched only the
  module list there.
- iOS's document picker, with the rest of the Apple work.
