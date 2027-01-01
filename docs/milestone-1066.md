# Milestone 1066: two-finger gestures

## Objective

A photo, a plan or a 3D map or scene widget is zoomed with two fingers. Nothing in frus heard them:
every finger went into the one-pointer input, so a second one was a second press, and what the
first was dragging jumped to where it came down.

## Decision

- **One finger has the window's press**, the first. Taps, scrolls and drags stay the work of one
  pointer, as they were.
- **A second finger on something that zooms takes the gesture over**: the innermost widget that
  `scales()`, or `InteractiveViewer`, that holds both fingers. The first finger's tap or drag is
  given up, a drag that had begun sending its end. A list already scrolling, a slider or a lifted
  item keep their finger.
- **Anywhere else the second finger waits.** If the first was a tap, the others are taps and presses
  of their own, in order. If it was a drag, the finger that is left goes on with it and presses
  nothing.
- **`GestureDetector::on_scale_start`, `on_scale_update`, `on_scale_end`** beside `on_pan_*`. One
  finger drags and two scale, so a detector may have both. The scale and the rotation are counted
  from the start whatever fingers come and go, and the rotation passes the half turn without a jump.
  There is one start and one end for the whole gesture.
- **A finger that comes or goes moves nothing**: the point between the fingers is elsewhere, and
  `delta` and the release velocity do not count it.
- **The scale of one axis** is only read when the fingers began apart along it. Otherwise it stays
  as it was: in the first trial, fingers in line that then turned gave a scale of eleven.
- **`ListenerEvent::pointer`** numbers the fingers, the least free number from 1, and 0 for the
  mouse. Each finger is followed by the listeners it went down in.
- **A finger whose end never came is let go of.** After the window loses the focus, a finger that says nothing before the
  next one comes down is taken to be gone: a finger no longer there would keep the press from all others.
- **Touchpads**: macOS says pinch and turn itself. Windows and browsers send the pinch as a wheel
  with Ctrl held, which becomes a whole small gesture over something that zooms, after a listener
  that keeps the wheel.

## Checks

- Arithmetic, and the window's side of it, in unit tests.
- **A browser** (Edge, touches sent by its own protocol) and **an Android 14 emulator** (touches written to the kernel's
  device, two at once), with one page: a detector, an `InteractiveViewer` and two buttons.

| Gesture | Browser | Android |
| --- | --- | --- |
| Fingers from 100 to 175 or 200 px apart, then a quarter turn | scale 1.75, rotation 1.571 | scale 2.000, rotation 1.571 |
| Pinch from 40 to 80 px about x = 160 in the viewport | the edge at 150 goes to 140, as computed | the same |
| Two buttons, the second pressed before the first lifts | "a" then "b" | the same |
| Ctrl and the wheel over the detector | scale 1.105, and the page itself does not zoom | |

## Not done

- The macOS touchpad's own events are only tested as units: no Mac at hand.
- Two gestures at once in two places, such as two sliders under two hands.
