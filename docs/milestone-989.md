# Milestone 989 — A screen that keeps itself out of screenshots

Issue #591: a banking screen, a password or one-time-code screen, or a private message could
not ask the system to keep it out of screenshots, screen recordings, screen sharing and the
recent-apps preview.

## The widget

`SensitiveContent::new(child)` marks its child as sensitive, as the reference's
`SensitiveContent` does. `.sensitivity(ContentSensitivity::…)` declares one of three levels,
also the reference's: `Sensitive` (the default), `AutoSensitive` and `NotSensitive`.

- **The whole window is protected, not the child's box.** No platform can hide part of a window
  from a capture.
- **The most sensitive one shown decides.** `ContentSensitivity` is ordered from the least
  sensitive to the most, and `Ui::content_sensitivity` returns the maximum of those painted
  this frame. A part of a screen that says it is not sensitive does not lift the protection
  another part asks for.
- **Leaving lifts it.** Once the last sensitive one has left the screen, after a sign-in for
  example, the window can be captured again.
- **`AutoSensitive` protects nothing yet.** On Android 15 it lets the system decide from the
  views it can see, and no system can see inside a frus window. It is kept so that the levels
  match the reference's.

The declaration travels like `PreferredOrientations`: a `Widget::content_sensitivity` hook, a
list kept in paint order, carried through cached subtrees, and forwarded by transparent
wrappers such as `Keyed`.

## The platforms

- **Android: `FLAG_SECURE` on the activity's window.** A screenshot is refused, a recording or a
  shared screen shows black, and the recent-apps preview is blank. The reference uses Android
  15's `View.setContentSensitivity`, which covers screen sharing only; the issue asked for
  screenshots too, which only `FLAG_SECURE` gives, on every version frus supports.
- **Windows: `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`**, from Windows 10 version 2004.
  Screenshots, recordings and screen sharing leave the window out. An older system refuses the
  call, which is logged, and the shell asks again next frame.
- **Linux, macOS, iOS and the web: nothing.** X11 and Wayland have no such request. macOS and
  iOS are left to their own shells (#60, #19). A page cannot stop its browser from capturing it.
  The widget's documentation says so.

## Two hangs on the way

The first Android version called android-activity's `AndroidApp::set_window_flags`, since a
native activity has `ANativeActivity_setWindowFlags`, which posts the change to the main thread
itself.

- **Called from the event loop, it never returned.** android-activity 0.6.1 takes its state's
  lock for writing there, and the shell runs inside `poll_events`, which holds the same lock for
  reading. The trace Android wrote when it reported the application as not responding showed
  the loop's thread waiting in `RwLock::write_contended` under `set_window_flags`.
- **Called from a thread of its own, it hung the loop instead.** The writer waited for the
  loop's read lock. The loop then asked for a second read (`native_window`, under
  `Window::inner_size`), and that read queued behind the waiting writer. `debuggerd` showed both
  threads.

android-activity 0.6.2 takes the lock for reading there. frus's lockfiles and its examples are
on 0.6.1, though, and an application may be too. The flag is therefore set through Java, like
the system bars: `FrusSystemBars.setSecure` makes the call on the UI thread, and
`frus_input.dex` was rebuilt for it (`scripts/build-input-dex.sh`). No unit test could have
found either hang; the emulator did.

## Checked

- **Windows**, with the `authentication` example's sign-in fields wrapped in `SensitiveContent`
  for the check only. `GetWindowDisplayAffinity` read `0x11` (`WDA_EXCLUDEFROMCAPTURE`) on the
  sign-in page, and a capture of the window's area showed the window behind it. After signing in
  it read `0`.
- **Android 14 emulator**, with the same change. `dumpsys window` listed `SECURE` among the
  window's flags on the sign-in page, and `screencap` came out entirely black. After signing in
  the flag was gone and the home page could be captured.

## Tests

`system_ui::tests::the_most_sensitive_part_shown_decides`,
`a_keyed_screen_is_still_sensitive` and
`a_sensitive_part_replayed_from_the_paint_cache_still_protects`, plus the widget's doctest.
The last one fails when the replay of cached subtrees leaves the sensitivities out (checked by
removing that line).
