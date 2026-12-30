# Milestone 1046: a video made smaller before it is sent

A phone films a hundred megabytes a minute and more. The messenger sent a picked video as it was: long
to send, long to fetch, and with the place it was filmed at written in it.

## What there is

- `VideoReduction` (`max_side`, `max_width`, `max_height`, `bit_rate`, `audio_bit_rate`, `sound`,
  `path`), with the `video-reduction` feature. `of` and `of_with` take a `DataSource`, the second says
  how far the work is; `of_bytes` takes a file held in memory, which is what a page has of a picked
  one. Dropping the future gives up, and leaves no file.
- `ReducedVideo`: its file, its bytes, its type, its size, how long it lasts, and a player for it.
- The messenger makes a picked video smaller, 720p at most, under a progress line.

## Decisions

- **The system's own decoder and encoder**, as for playing and filming: the transcoder of Windows,
  GStreamer, `MediaCodec` twice with an OpenGL texture between the two, and in a browser the video
  played unseen and recorded again. No codec is added to the application.
- **The rate follows the size**, about 2.5 million bits a second for 720p, and never passes what the
  video has: a video already small is not made heavier for nothing.
- **Written standing.** A phone writes its videos lying, with a note that says to turn them. The new
  one needs no note, except on Android, which writes the pictures as they are held, with the note.
- **Written aside, then named.** Nobody sees half a file, and the result may take the original's name.
- **The place is left out.** Windows' transcoder copies it from one file to the other, where the
  others do not: the boxes that hold it are blanked in the file it wrote. A test on a film that says
  where it was made found this one.
- **On Android, frus turns the colours itself.** A phone's encoder made the numbers of standard
  definition out of what is drawn, whatever the size, and wrote that a 720p film had those of high
  definition: a green of 0, 255, 0 played as 0, 211, 0. The file now says what it holds. The graphics
  driver made the opposite mistake on the way in, so the film's own numbers are read
  (`GL_EXT_YUV_target`) and turned by what the film says of them.
- **A browser's recorder stops while the video stands still**, for want of bytes or of a decoder fast
  enough, and while the page is hidden. Recorded all the same, a four second film lasted seven.

## How it was tried

A film of 1080p, 10 s and 17.4 MB, asked for at 640 pixels; the same turned, without sound, in WebM, at
60 pictures a second with a sound of 22 kHz; a sound alone, words, nothing at all.

| | Size | Time |
|---|---|---|
| Windows | 0.93 MB | 1.6 s, 5.8 s the first time |
| Linux, in WSL, without a graphics card | 0.94 MB | 4.7 s |
| Edge | 0.49 MB | the film's 10 s, and the time to open it |
| Android 16, emulator, everything in software | 1.18 MB | 29 s, on a busy machine |

On a mid-range phone of 2019 (Huawei STK-L21, Android 10), asked for at 1280 pixels:

| | Before | After | Time |
|---|---|---|---|
| 1080p H.264, 20 s | 42.6 MB | 7.2 MB | 11.3 s |
| 1080p HEVC, 8 s | 12.3 MB | 2.9 MB | 4.2 s |
| 4K H.264, 8 s | 38.6 MB | 2.7 MB | 11.6 s |

There, a film of each standard of colour, made smaller to 1280 and to 640 pixels, has the original's
colours to within 3 of 255.

The pictures were compared with the original's, and the loudness of the sound. In the tests, on Windows
and Linux: the size, the pictures, a turned film, the place left out, a film given up, and what cannot
be read.

## Known differences

- Windows says 15 pictures a second of a WebM that has 30. Under 24, 30 are written: a film that has
  fewer shows some of them twice.
- Windows writes the sound at 44.1 or 48 kHz, and at 96, 128, 160 or 192 kbit/s, the nearest.
- Where Linux has no H.264 encoder the result is a WebM.

- Where Android's graphics lack `GL_EXT_YUV_target`, as on the emulator, the most vivid colours of a
  film in high definition are a little off: a magenta of 231, 0, 244 where 251, 0, 252 was meant.

## Not done

macOS and iOS answer `VideoReductionError::Unsupported`. Not tried in Firefox or Safari, nor with a
film in HDR. Trimming and joining.
