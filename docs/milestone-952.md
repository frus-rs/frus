# Milestone 952 — Sound on the main line, and recording in the browser

## Objective

The stability audit's T-33 asks for an audio player and a recorder. Milestone 902 built the
player and 903 the recorder, each on a branch of its own that never joined the rest of the
work. 903 compiled the web recorder for wasm but never ran it in a browser.

This milestone brings both onto the main line of work and runs the web half on a phone.

## Bringing 902 and 903 in

Both applied cleanly. The only conflict was the changelog, where both entries are kept. The
video's dex, which carries 903's `FrusRecorder`, was not touched by the work in between.

## The recorder's clock panicked in the browser

903's recorder kept its time with `std::time::Instant`, which leaves out the pauses from
`elapsed()` and a recording's `duration`. In the browser `std` has no clock:
`Instant::now()` panics with "time not implemented on this platform". So
`AudioRecorder::start` stopped the whole application on the web, right after the microphone
was granted. The browser then kept the microphone open until the page was reloaded.

The recorder now uses `web_time::Instant`, as the rest of the shell already does. It reads
`performance.now()` in the browser and is `std`'s clock everywhere else.

## Checked in the phone's browser

A temporary probe in `frus-hello` (not committed) was built for the web and opened in the
phone's Chrome (version 159) at `http://localhost`, through `adb reverse`. The console was
read over remote debugging. Browsers only play sound after a tap, so the probe started from
the counter's `+` button:

- **Before the fix.** `Permission::Microphone.request()` showed Chrome's question and gave
  `Granted`. `start` then panicked as described above.
- **After the fix.**
  - `start` → `Ok`.
  - After 1.57 s of recording: `pause`, then 0.5 s paused with `elapsed()` unchanged, then
    `resume`.
  - Stopped at 3.03 s: an `audio/mp4` recording (the first type on the list) of 47 KB,
    starting with an `ftyp isom` box, at a `blob:` address.
  - The level peaked at 0.29 while recording.
  - `Recording::player()` opened it, gave a duration of 2.89 s and played it to its end.
  - A second recorder started and was cancelled; it then said it was not recording.
- **The microphone is let go.** The phone's audio log shows Chrome's recording stop as soon
  as `stop` returned, and again after `cancel`.

The browser's own duration (2.89 s) is a little shorter than the recorder's clock (3.03 s),
most likely because the clock counts from the call to `start`, before the browser's recorder delivers its first
data.

fmt, the shell's 889 tests and the facade's check pass. So does clippy on Linux, Android,
wasm and Windows.

## Left open

- macOS, iOS and Linux still answer `Unsupported` for both playing and recording.
