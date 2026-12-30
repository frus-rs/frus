# Milestone 1045: a still picture out of a video

A conversation, a list or a gallery shows what a video is before it plays. frus could play one and
film one, and had no way to take a picture out of it: the messenger showed a dark square.

## What there is

- `VideoStill` (`at`, `max_side`, `max_width`, `max_height`, `quality`), which gives a
  `ReducedImage`: a JPEG, upright, its type and its size. `of` takes a `DataSource`, `of_bytes` a
  file held in memory, which is what a page has of a picked one. It needs the `video` and `images`
  features.
- `frus_image::reduce_pixels` and `frus_image::turn`: the end of `reduce`, for pixels that do not
  come from a file.
- The messenger sends a small picture with each video, in the message itself: it is there before
  the video is fetched, and nothing more has to be kept on the server.

## Decisions

- **The platform's own reader**, the one that plays: Media Foundation, GStreamer,
  `MediaMetadataRetriever`, a hidden `<video>`. What plays gives a picture, and no codec is added to
  the application.
- **The picture shown at that moment**, not the nearest one that stands by itself, which can be
  seconds away. It costs the decoding from that one to the moment.
- **Past the end, the last one**, rather than an error: a length is often known to the second only.
- **A picture that cannot be taken is not a failure to send**: the messenger's video goes without.

## Fixed on the way

A film held in the application (`DataSource::Asset`) is written to the cache once, for the player to
read. Two readers asking at the same moment shared one temporary file, and one of them failed. They
now take turns.

## Checked

- The same tests on Windows and Linux: the moments, past the end, smaller, from memory, a film held
  on its side, files that are not videos, eight asking for one film at once.
- One trial application on Windows, in Edge and on an Android 16 emulator, and its films on Linux: a film of 1920 by 1080,
  one held on its side, a WebM without a length, an address, an address with nothing behind it.
  The pictures were looked at: the film shows its seconds.
- In the messenger, in Edge: a video filmed by the browser's fake camera shows its picture on both
  sides of the conversation.

## Known differences

Media Foundation counts from the first picture's own time in the file, where the other platforms
count from zero: with B-frames, the picture is one or two frames early. frus's player on Windows has
the same clock, so it is the picture the player shows there.

Android and GStreamer cannot move in a WebM without an index, which is what a browser's recorder
writes: its first picture is given.

On the emulator, the 1080p film's colours are a little off (a magenta of 214, 0, 255 where 255, 0, 255
was meant), and the WebM's are exact: Android's own decoder there seems to read the colours of high
definition as those of standard definition. A phone has not been tried.

## Not done

macOS and iOS answer `VideoError::Unsupported`. Not tried in Firefox or Safari. Reducing a video.
