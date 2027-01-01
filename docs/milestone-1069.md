# Milestone 1069: a mouse on Android

## Objective

A tablet with a mouse or a touchpad is common, and Android runs on laptops. There, frus took the
mouse for a finger: a drag over text scrolled it, a right click was a tap, and the wheel and the
hover did nothing. The buttons of milestone 1068 were heard everywhere but there.

## Why

winit's Android event loop reads the input queue and makes a touch of every pointer. It drops the
hover, the wheel and the button presses, and says neither which buttons are held nor that the
pointer is a mouse. Nothing can be read afterwards: an event is taken off the queue for good.

## Decision

- **frus reads the queue itself**, at the beginning of each turn of the loop, before winit does, through
  `android-activity`, the public interface winit uses. It gives the shell the events winit gives on
  a desktop, so nothing above knows the difference. Fingers come out as they did.
- **frus stays the queue's only reader.** An event that comes in between frus's reading and winit's would
  be a finger again. `android-activity` allows one reader at a time, so frus keeps its own until the
  next turn, and winit finds the queue taken. It says so with a `tracing` warning, which no logger
  hears unless the application turns `tracing`'s `log` feature on.
- **The keys come with it.** frus now maps Android's keys to winit's names, with the layout of the
  keyboard and its dead keys as before.
- **The buttons are read by comparing** which were held and which are, rather than from the
  press and release events: a missed event mends itself (`app/mouse_events.rs`, which is tested on
  any machine).
- **A touchpad's two fingers stay fingers.** Android makes up touches with no button held for a
  scroll or a pinch: they scroll and zoom as on the screen.
- **The pointer's shape** is given to the window's root view. The system only looks at it as a hover goes
  by, so a hover is handed on once read.
- **A native view** has the main button as a finger, as before. The wheel goes to it as a wheel, and
  comes back to frus when nothing in it scrolls.

Rejected: a copy of winit, for every application to build in place of the real one; and reading the mouse
in Java, since the window gives its whole queue to the native side and its views see nothing.

## Found on the way

- Events that waited for a frame are answered together, and the speed of a drag was read from when
  they were answered: a slow drag let go of could report fifty times its speed. Android dates each
  event, and that date is now used, for the fingers as well.
- Enter, Space and Tab were the characters they write: a shortcut bound to them never answered.
- The process ended by running the C++ libraries' destructors while other threads were at work. With
  a web view, the system reported a crash on the emulator. It now ends at once.

## Checks

- The mouse's events in unit tests.
- **An Android 14 emulator with a virtual USB mouse**, made by the system's own `hid` tool, so that the
  events come through the kernel: hover, each button's click, drags with each, two buttons at once,
  the side buttons, the wheel both ways, the pointer's shape over a text field, a list turned by the
  wheel, a web page clicked, dragged and turned, and a page too short giving its wheel back to the
  list. Drags at a steady speed report that speed.
- Fingers, flings, a pen's tap, a keyboard with Ctrl, Shift and repeated keys, and a key held while the
  home screen comes up. Nothing runs while nothing happens.
- An application with a web view, closed by the Back button: 7 crashes in 7 closings before, none in 14
  after.

## Not done

- A real tablet with a real mouse, a touchpad's gestures and a pen's hover were not tried.
- A native view hears neither the other buttons nor the hover.
- The pointer's capture, for a game that turns a camera without end, is not offered on any platform.
