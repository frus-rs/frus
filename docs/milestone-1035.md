# Milestone 1035: videos from the camera

`CameraController` gave the preview, pictures and the raw frames, and no video (L-058). With the
`video-recording` feature it records one, with the microphone's sound:
`start_video_recording`, `pause_video_recording`, `resume_video_recording`,
`stop_video_recording`.

## A listener of the frames, not another camera output

A platform's camera can usually write to an encoder itself. That needs the capture session made
again with another output, at the start and at the end: the preview blinks, and the simplest Android
cameras do not promise a third output next to the preview and the pictures.

frus already has each frame in memory, for the preview. The recorder is one more listener of them:
it copies the frame into the platform's encoder, on the camera's thread. So:

- nothing about the camera changes when a recording starts or stops;
- pictures and the image stream go on;
- another camera can take over in the middle of a recording. Its frames are turned and scaled on
  the processor into the picture the file began with; the usual frame is copied as it is;
- the same code serves Android, Windows and Linux.

The price is one copy of each frame. A frame that comes while the encoder is behind is left out,
and the ones after it keep their time.

## The encoders

- **Android**: `MediaCodec` and `MediaMuxer`, in Java, in the video's dex. The first encoder of the
  device that takes the size is used, the hardware's first. The file says how it must be turned.
- **Windows**: Media Foundation's sink writer, with the graphics card's encoder, or the system's
  where the card refuses.
- **Linux**: a GStreamer pipeline fed through an `appsrc`. H.264 and AAC in an MPEG-4 where the
  machine has encoders for them, else VP8 and Opus in a WebM, which the plugins every desktop has
  can write.
- **The web**: the browser's `MediaRecorder` on the camera's stream. It keeps to one camera, so
  `set_description` answers `Unsupported` while it records.

## Time

The recording begins with its first picture, and its clock stops while it is paused. The sound is
placed right after the sound before it, unless the clock says some was left out: pieces of sound
arrive less evenly than they were heard, and following their arrival would make clicks.

## When the camera closes

The application goes to the background, `pause_preview`, `dispose`: the recording ends and its file
is closed at once. An MPEG-4 that was not closed plays nowhere, and the system may end an
application in the background without a word. `stop_video_recording` still gives the video.

## Also

A line commented out in the manifest's permissions (`# microphone = "…"`) stopped `frus build` with
an error. Commented lines are now left out of every table the tool reads this way.

On Linux, asking GStreamer for a message when none was waiting released a null pointer, and
GStreamer printed a `CRITICAL` line at the start of every recording with sound, the audio
recorder's included. The files were not affected.

## What a frame costs

The preview must not slow down because a video is being recorded, and frames a second do not show
it: a camera in a dark room is slower than any encoder. The log gives the camera's thread's time for
each frame when a recording ends. On a 2019 phone at 720p, in an optimised build:

- 24 ms at first, most of it reading the colours a byte at a time: an Android camera's memory is slow
  to read that way. They are now copied by whole rows, then put in order.
- about 50 ms for each frame after changing to the front camera, which is mounted half a turn from
  the other one. That turn is now a copy too, and the rows reversed.
- 8 to 10 ms after both.

## Checked

- Tests: the frame's copy, turn and scaling in each layout, the states of a recording, and a real
  file written and read back with the platform's own encoder (Windows; on Linux openh264 and VP8,
  with sound and without).
- An Android 10 phone without sound, and an Android 14 emulator with it: a pause, a picture taken
  while recording, a change of camera, the application sent to the background, and the video played
  back.
- Edge, with its simulated camera and microphone: the same, but for the change of camera.

## Not checked

- A real webcam and microphone on Windows and Linux; Firefox and Safari.
- A phone's camera in bright light, at its full 30 frames a second, and 1080p.

macOS and iOS have no camera in frus yet, so nothing to record.
