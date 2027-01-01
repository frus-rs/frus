# Milestone 1068: the other mouse buttons, and keys that come up

## Objective

A 3D map or scene widget is carried with the main button, turned with the right one or the middle
one, and flown over with W, A, S and D. frus heard the right button go down, to open a menu, and
nothing else of it; the middle one not at all; and it heard keys go down, never up.

## Decision

- **Each other button is a press of its own**, beside the main one, whose taps, scrolls and long
  presses stay as they were. Two buttons may drag at once.
- **`GestureDetector::on_button_pan(button, ...)`** is one callback with a `PanEvent`, not three for
  each of five buttons, and **`on_button_tap`** the click. For the main button they stand for the
  callbacks there already are.
- **A right click's menu opens as the button goes down, as before, unless the button may drag**
  there: it then waits for the button to lift, and a drag past the slop opens none.
- **`Listener::buttons`** names the buttons a raw listener hears. The main one alone by default: a
  drawing surface written before this does not begin to draw with the right button. An event has
  the button that changed, those held, and the modifier keys.
- **`KeyboardListener::events`** hears `Down`, `Repeat` and `Up`, each with the key's place
  (`PhysicalKey`, the browsers' names) and with what the layout writes. Movement keys are chosen for
  their place: on a French keyboard, W, A, S and D are not together.
- **A release goes to whoever heard the press**, wherever the focus is by then. When the window loses
  the keyboard, each key held comes up, and a drag ends without a throw. Otherwise a camera would
  go on moving for ever.
- **`key_held`, `keys_held`, `modifiers_held`** say what is down now, for what moves at each frame.
- **`EventAnswer`** is the answer to a wheel and to a key. It was `WheelAnswer` in milestone 1064,
  which no release has had.

## Found on the way

- With anything focused, a key without a modifier was never offered to the shortcuts: it was taken
  for typing, in a field or not. The arrows of a `FocusableActionDetector` did nothing.
- Of two keyboard listeners one inside the other, the outer one was asked first.
- `Responsive` dropped the shortcuts at the top of what it shows.
- winit presses the keys already held for a window that takes the focus (Windows, X11). Enter on a
  button that opens a window could press a button there. These presses are left out.
- In a browser, the release of a key was hidden with the browser's own shortcuts: W held, then Ctrl,
  then W let go of, and W stayed held.
- On Android, winit never says which modifier keys are held, so Ctrl+S on a keyboard was an `s`. They
  are now read from the keys held.

## Checks

- The routing of buttons and keys in unit tests, through the shell's own test driver.
- **A browser** (Edge, by its own protocol): drags with the right and the middle button out of the
  widget, clicks, the left and the right together, and the browser's own menu kept away; a key
  held, repeated, let go of under Shift and under Ctrl, and lost with the page's focus; a `z` typed in
  the place of W.
- **Windows**, with messages posted to the window: the same drags and clicks, a key held, repeated and
  let go of, and one held when the window loses the keyboard.
- **An Android 14 emulator**, with keys written to the kernel's device: held, repeated, with Shift and
  with Ctrl, and lost by going back to the home screen.

## Not done

- **On Android a mouse is a finger**: winit says nothing of its buttons. Keys are heard.
