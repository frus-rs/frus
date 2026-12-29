# Milestone 1036: what a messaging application asked for

Before the messenger example, its design was held against what frus offers. Three things a
conversation with photographs needs were missing.

## A picture from a file, or from bytes in memory

`Image::network` was the only source an application could give at run time. `Image::memory` takes
`&'static [u8]`, made for what is embedded in the program; a photograph the camera has just taken
had to be leaked or turned into a texture by hand.

- `Image::file(path)` shows a file of the device. `Image::forget_file` drops the decoded picture
  when the file has changed behind it.
- `Image::bytes(&ImageBytes)` shows bytes the application holds. An `ImageBytes` is made once and
  kept with the screen's state; its copies are the same picture, so a rebuild does not decode it
  again. In a browser, which has no files, it is the way for a picked picture.

Both go through the store of the fetched pictures: read on a background thread, decoded at the
size shown, counted in the same memory budget, and never read when they have left the screen
first. `ImageBytes::dimensions` reads its size from
the header, for the place it will take in a message.

A failure is remembered and shows the error's placeholder. An `ImageBytes` does not compare
its content: two made from the same bytes are two pictures.

## A photograph stands upright

A phone's camera writes the sensor's pixels as they lie and notes in the EXIF how the phone was
held. The decoder ignored that note, so a photo taken upright was shown on its side. It is now
applied in `decode`, `decode_at` and their kin, with the size read from the header changed over
to match. The size asked of `decode_at` is the upright picture's. For a JPEG reduced while it is
decoded, the turn comes after the reduction, on the few pixels left.

## `on_lifecycle` on `FrusApp`

Only an `Application` with messages was told that it goes to the background. One made of
components had no way to stop asking its server for news when nobody looks.
`FrusApp::on_lifecycle` gives it the same `Lifecycle`.

## Today, in a browser

The messenger's first conversation opened on the web stopped the page: `CalendarDate::today` read
`std::time::SystemTime`, which panics there. `ChatList` calls it to write "Today" over a day, and
the date pickers to know where to open. It now goes through `web-time`, as the rest of frus does.
Every test ran natively, where the call works: only the page itself could show it.

## Looked at and left

There is still no built-in WebSocket client: the `websocket` example brings its own. The messenger
uses plain requests that wait for news, which also bring back what was missed while the
application was closed.
