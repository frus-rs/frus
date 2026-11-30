# Milestone 865 — The front camera's preview stands upright

## The fault

On the test phone (Huawei STK-L21, Android 10), the camera screen of the demo application
showed the front camera's preview upside down. The back camera's was upright, and a picture
taken with either camera was upright.

## Root cause

`preview_orientation` (in `frus-shell/src/camera.rs`) gave the front camera
`FrameOrientation::new((sensor + display) / 90, mirrored: true)`.

`(sensor + display) % 360` is the right clockwise turn for the front camera's picture
*unmirrored*: it is what the JPEG's orientation says. The selfie preview is that upright
picture mirrored left to right, so it is "turn by `r`, then mirror".

A `FrameOrientation` works the other way round: it mirrors first, then turns (the shader in
`frus-gpu/src/external.rs`, and `FrameOrientation::map_point`, undo the turn and then the
mirror). A mirror reverses the direction of a turn: mirroring after a turn of `r` is the same
as mirroring before a turn of `-r`. The preview therefore needs `(360 - r) % 360`, and the
code used `r`. The two differ by 180° whenever `r` is 90° or 270°, so the face was upside down
with the phone held upright (sensor at 270°, display at 0°: `r` = 270°, the preview needs 90°)
and with it held at 180°; at 90° and 270° of display `r` is 0° or 180° and both agree, which is
why a test in landscape would not have seen it.

This is also the standard rule for a front camera's display orientation on Android: compute
`(sensor + display) % 360` for the picture, then take `(360 - that) % 360` for a preview that
is mirrored before it is turned.

The existing test asserted the wrong value (three quarter turns for a front sensor at 270° on
an upright display). It was written from the same formula as the code, so it could not catch
it.

## The fix

- `picture_degrees(lens, sensor, display)`: the clockwise turn that stands the *picture*
  upright, unmirrored. Front: `(sensor + display) % 360`; back and external:
  `(sensor - display) % 360`.
- `preview_orientation` turns the back camera by that and the front camera by its opposite,
  mirrored. The image stream (`CameraImage::orientation`) is given the same orientation, so a
  scanner's corners, mapped with `FrameOrientation::map_point`, land on the preview where the
  code is.
- The still capture sets `JPEG_ORIENTATION` from `picture_degrees`, not from the preview's
  quarter turns. The value is unchanged from before (the old preview turn was the picture's
  turn), and it now stays right on its own.

Windows (`camera_windows.rs`) draws every webcam as it comes, unturned and unmirrored, and the
web (`camera_web.rs`) mirrors the front camera without a turn: neither combines a turn with a
mirror, so neither has the fault.

## Tests

`frus-shell` (`camera.rs`):

- `a_front_camera_is_mirrored_and_turns_against_its_picture`: the preview's turns for a front
  sensor at 270° on displays at 0°, 90° and 270°, and at 90° on an upright display, with the
  picture's degrees beside them. Fails before the fix (3 turns where 1 is right).
- `the_selfie_preview_is_the_upright_picture_mirrored`: for every sensor and display angle,
  every point of the frame lands where the upright picture puts it, mirrored left to right.
  This states what the preview must show rather than repeating a formula. Fails before the
  fix for half the cases.

## Device evidence

Huawei STK-L21, Android 10, release APK of the demo. The front camera reports its sensor at
270°.

- Before (the master build): with the phone held upright, the front preview showed the face
  upside down. A picture taken then was upright: the phone's camera service turns the JPEG's
  pixels itself.
- After (this branch): with the phone held upright, the front preview stands upright and is
  still mirrored (the face on the side a mirror shows it); a picture taken then is upright and
  unmirrored. The back camera's preview and picture are upright, as before.
- With the display turned to 90° (`user_rotation`, the phone itself still upright), the front
  preview turns with the screen as it should for a turned phone and stays mirrored; the picture
  taken then is the preview unmirrored.

## Not done

- There is no camera on iOS, macOS or Linux yet; when one comes, its orientation must follow
  the same rule (mirror first, then the opposite of the picture's turn).
