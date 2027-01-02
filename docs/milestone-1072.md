# Milestone 1072: a captured mouse through a remote desktop

## Objective

`PointerCapture` (milestone 1071) reads how far the mouse goes. Through a remote desktop, and in many
virtual machines, Windows is told where the pointer is instead. winit hands those places on as
movements: a captured camera leapt by thousands of pixels at each one. Milestone 1071 said that such a
mouse would be silent, which was wrong.

## Decision

- **frus reads the raw messages before winit** while the mouse is captured, through winit's message hook.
  A place is kept from winit, and the movement is from one place to the next. Nothing is read
  otherwise, and a mouse that counts its movements goes through winit as before.
- **The pointer is put back in the middle of the window** before it gets to an edge. It belongs to the
  machine of the person, and stops at the edge of their screen; a remote desktop moves it there when a
  program moves it here.
- **The pointer may not have gone yet** when the next places come. They go on from the last one, until
  one is nearer to the middle than to it: the pointer has arrived, and the rest counts from there.
- **It is sent again after a quarter of a second** when it has not gone. A place that was on its way puts
  it back where it was, and it then ran to the edge and stayed there: one trial in three, when frus
  waited for thirty places instead.
- **A machine that does not follow** keeps what it can have: the movements up to the edge of the screen.
- It is found out from the messages and not from whether the session is a remote one, which a virtual
  machine does not say.

## Checks

- The places made into movements, in unit tests: put back at once, late, every other
  time, and never.
- On Windows, places sent as a remote desktop sends them, to the trial's own window: 3000 pixels to the
  left on a screen 1920 wide, six times over. Between 92 % and all of it was there, and none of the
  leaps. What is missing was lost at the edge, when the pointer had to be sent a second time. With a
  pointer that does not follow, the movements stop at the edge.

## Not done

- No real remote desktop, nor virtual machine, was tried. One was since: the leaps were gone, but the
  pointer did not go back to the middle. See milestone 1073.
