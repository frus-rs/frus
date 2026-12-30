# Milestone 1047: the colours of films and of the camera on Android

`VideoReduction` had written files that lied about their colours on Android (J1046). The other places
where frus reads or writes a film there were looked at in the same way.

## What was wrong

- **The player guessed.** 720 rows or more were taken for BT.709, fewer for BT.601, whatever the file
  said. A 720p film in BT.601, which is what frus itself writes, played with the wrong colours.
- **A recorded video said nothing.** Its pictures are BT.601; a player that has to guess takes 720p
  for BT.709. The same on Windows. Linux said it already.
- **The camera's range was taken for a video's.** Android gives `YUV_420_888` as in a JPEG, from 0 to
  255. The preview and the recording read it as 16 to 235: blacks and whites were lost.

## What there is

- The player reads the standard and the range with the turn, in one pass over the file. A file that
  does not say is taken for what Android takes it for: BT.601 up to 720x576, BT.709 above.
- The recorder says BT.601, limited range, on Android and on Windows.
- The camera's pictures are brought into the limited range before they are encoded, and the preview
  is shown as full range. `CameraImageFormat` says which range a frame has; the frames an application
  receives are untouched.

## Decisions

- **Limited range in the file**, not a file that says "full": few players expect one.
- **The files keep BT.601** rather than being turned to BT.709: the numbers are the camera's own, and
  the file says so.

## How it was tried

On a phone with Android 10, with six bars of colour. Four films (1080p and 480p in BT.709, 720p and
480p in BT.601) play within 3 of 255 of the original. The recorder's encoder, given the same bars,
writes `smpte170m`, limited, at 720p and 480p, where it wrote nothing. On Windows the test of the
recorder reads the standard back.

On the emulator, whose camera films a drawn scene: Android's own camera service gives these frames as
full-range BT.601 (data space `0x8c20000`), and their luma goes from 15 to 251. The main hues of the
preview and of a recorded video are within 5 of 255 of those of a photograph by the same camera.

`VideoStill` leaves the colours to the system. On that phone BT.601 is exact, and the most vivid
colours of BT.709 are up to 16 of 255 off: a magenta of 239, 1, 247. Left so.

## Not done

BT.2020 plays with BT.709's matrix, as before. No phone's camera was opened.
