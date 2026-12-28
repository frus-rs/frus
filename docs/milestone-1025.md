# Milestone 1025: video, sound and recording on Linux

`VideoPlayerController`, `AudioPlayer` and `AudioRecorder` answered `Unsupported` on Linux
(milestones 797, 902 and 903 left it open). They now work there, through GStreamer.

## Why GStreamer, and why at run time

It plays, streams, seeks, records and keeps the clock, with whatever decoders the system has,
and GNOME and KDE install it. The alternatives were less: a decoder of our own is one format,
and the sound servers' libraries decode nothing.

It is opened with `dlopen` the first time a clip or a recording asks for it. Linking to it would
have asked every Linux developer for its `-dev` packages, and stopped an application from
starting on a machine without it. Where it is missing, or one of its plugins, the application
starts and the call answers an error that names the package. `libc`, already in the tree, is all
it takes: no new dependency.

`gstreamer.rs` declares the forty-odd functions used, from the C interface that has been stable
for all of 1.x.

## The player

- **`playbin`** opens the source and plays the sound. Its pictures come to an `appsink` when they
  are due, on GStreamer's own thread, and go into the clip's texture as the decoder made them
  (NV12 or I420, with their matrix and range): the GPU does the colours.
- **No polling.** GStreamer's messages are handed over as they are posted, and the clip's thread
  sleeps until it is told something. It wakes four times a second to report the position while the
  clip plays; paused, nothing runs.
- **Like the other platforms:** a phone's video is turned the way it was held, and voices keep
  their pitch at another speed, where the plugins for it are installed.
- **A server that does not answer** is only "Internal data stream error" to GStreamer; the error
  says that the address does not answer. "Not Found" and the like are passed on.

## The recorder

One pipeline, from the desktop's chosen microphone to AAC in an `.m4a`, with the first encoder
found of `fdkaacenc`, `avenc_aac` and `voaacenc`. The level comes from the samples themselves.

With no microphone, GStreamer warns and goes on with silence of its own. The recorder takes the
warning for what it is and answers `RecordError::NoMicrophone`, leaving no file behind.

## Tests

- Without GStreamer: addresses, colour spaces, padded rows, the quoting of paths.
- With it (`-- --ignored gstreamer`, which CI now runs on Linux): the demo's clip opens, seeks
  while paused, loops, plays at twice the speed and ends; the same from a local HTTP server, and a
  404; a file that is no clip and an address that does not answer; a tone recorded with a pause
  and played back; no microphone.

## Checked by hand

In WSL (Ubuntu 24.04, GStreamer 1.24), in a window: the built-in clip, an MP4 from the network and
an HLS stream, their colours right. GStreamer took about 3 % of a core for the built-in clip, and
nothing once it was paused. Recording through `autoaudiosrc` from the sound server, stopped while
paused, and cancelled.

GStreamer prints one `gst_mini_object_unref` warning as its AAC encoder closes a recording. It comes
from that encoder's thread, and the file is complete.

## Not done

- A looping clip goes back to its beginning with a seek, so there may be a short gap.
- The controller is not told which part of a network clip is downloaded.
- HDR pictures (BT.2020) are drawn with BT.709's matrix.
- A real microphone and a machine with a GPU were not tried.
- macOS and iOS still answer `Unsupported`.
