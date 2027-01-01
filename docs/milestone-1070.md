# Milestone 1070: the whole mouse in a native view, on Android

## Objective

Milestone 1069 gave a native view the main button of the mouse as a finger, and the wheel. A web page
had no right click and no middle click, a drag scrolled it where a mouse selects text, and nothing
of the hover was meant for it.

## Decision

- **The views hear the window's own events.** A native view is a real view, laid out in the window where
  frus draws it. An event frus reads and declares not handled goes on to the window, which takes it
  to the view under the pointer: it arrives whole, with the button that changed, which Android lets
  no application write into an event it makes.
- **frus says who may hear them.** The window does not know what frus draws over a view. Before handing
  an event on, frus names the view the mouse is over, or none under a dialog, a menu or a button
  (`FrusPlatformViews.mouse`), and the views' container lets that one hear and no other.
- **A press belongs to where it began** until the last button is up: a selection in a page may go out of
  it, and a drag in frus may go over a view.
- **A button let go of outside its view is told to the view**, at its nearest edge. Android only sends
  it to what is under the pointer.
- **The wheel stays as in milestone 1069**: made by frus, since a view that does not scroll gives it back.

Rejected: writing the events in Java as for the fingers. The button that changed cannot be set, and a
web page takes its `mousedown` from it.

## Found on the way

- A mouse press on frus did not take the keyboard from a native field, as a finger's press does.
- A hover reached a web page through what frus had drawn over it.

## Checks

- Whose each event is, in unit tests.
- **An Android 14 emulator with the virtual USB mouse of milestone 1069**: in a web page, the hover, a
  click of each button, `contextmenu`, a selection carried out of the page and let go of there; the
  pointer over the page, over a native field and over a frus button that covers the page, which
  the page does not hear clicked; a right-button drag from frus over the page, which the page does not
  hear; the keyboard opened by a native field and closed by a press on frus;
  the system's own menu on a right click in that field; the wheel.

## Not done

- No real tablet was tried.
- Two native views one over the other: the one the window has on top is asked, which is the last made.
