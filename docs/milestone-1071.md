# Milestone 1071: the mouse taken whole

## Objective

Turning a 3D camera with the mouse stopped where the pointer met the edge of the screen. No widget
could hide the pointer, hold it, and read how far the mouse itself went.

## Decision

- **A widget, `PointerCapture`**, and two ways to ask: `active`, for as long as the application says so,
  and `while_held`, while a button pressed on the child is dragged. The first is a first-person view,
  the second an orbiting camera.
- **A click stays a click.** `while_held` takes the mouse after 4 pixels. The child then hears its
  press cancelled, and those pixels are in the first movement. The menu of the right button waits for
  it to lift, as it does over what that button drags (milestone 1068).
- **While it is captured the mouse is the widget's alone**: movements, buttons, wheel. The pointer is
  somewhere under the scene or beside it, and a click there must press nothing.
- **The movements are the mouse's own**, told once a turn of the loop: a mouse counts up to eight
  thousand of them a second.
- **The person gets the pointer back**: with the window's focus, when the widget goes, when an overlay
  covers the middle of it, with Escape in a browser. A capture lost is not taken again by itself, or
  the pointer could not be had back. It waits for `active` to have been false, or for a click on the
  widget, which is also what a browser wants before it allows one.
- **Where the system refuses**, a button held goes on with the movements of the pointer, and `active`
  is told `false`.

## On each platform

- **Windows, macOS, Wayland**: winit locks the pointer, and its device events say the movements.
- **X11**: winit only confines the pointer. That is enough, since the movements come from the mouse and
  not from the pointer; it is put back where it was at the end.
- **The web**: the browser's pointer lock. It answers later and may refuse, which `pointerlockchange`
  and `pointerlockerror` say.
- **Android**: `View.requestPointerCapture`, since Android 8, asked for by the input bridge's view, which
  hears when the window has it and when it loses it. The events come in the queue milestone 1069
  reads, as a relative mouse, or as a touchpad that says where its fingers are.
- **iOS** is not done.

Rejected: putting the pointer back in the middle after each movement. It loses movements, and neither a
browser nor Android can do it.

## Found on the way

- **X11 gives each movement twice** to the client that holds the pointer, as the holder and as one
  that listens to the screen. winit passes both on, and a camera turned twice as fast. The second of
  each pair is left out.
- **In a browser, winit keeps the movements to itself while the canvas has not the focus**, which it
  loses to the accessible button just clicked: "Play" captured the mouse, and nothing moved. They are
  asked for always.
- **Android ends the press under way as the capture begins**, and says nothing of a button let go of
  meanwhile: it stayed held. The first event of the capture is compared with what was held before.

## Checks

- The widget and the shell's side in unit tests, with a system that accepts, answers later, refuses
  and takes the pointer back.
- **Windows**, real mouse input sent to the trial's own window: 4800 pixels to the left in one drag with
  the pointer held, the click that stays a click, the window minimised and back, the click that
  captures again.
- **Edge**, through its own debugging protocol: the same, with the lock taken back by the page.
- **An Android 14 emulator with a virtual USB mouse**: the same, with a finger on a button meanwhile
  and the notifications pulled down.
- **Linux, X11** under Xvfb: the same, and the speed of the movements.

## Not done

- iOS, whose pointer lock needs a Mac to try.
- macOS and Wayland go through winit's lock and were not tried here, nor Firefox and Safari.
- A captured touchpad on Android is read, and was not tried.
- On Windows, a mouse that only says where it is, as through a remote desktop, captures and says no
  movement: winit passes on the relative ones alone.
