# Milestone 924 — An Apple-style context menu

Part of the Cupertino family in the stability audit (T-54), after the scrollbar (923). It
completes the family.

## Objective

`CupertinoContextMenu` and `CupertinoContextMenuAction`, matching the reference's:

- held, the wrapped widget is shown over a dimmed screen (`0x6604040F`), up to 1.15 times
  larger, less where the screen has no room for that (never less than 1.02), its corners rounded
  to 12;
- a sheet of actions 250 points wide with corners of 13, in the sheet's grey (`0xFFF1F1F1`,
  `0xFF212122` in the dark), a 0.4-point line between two actions, scrolling with an Apple
  scrollbar where the screen is too short for it;
- in portrait, the preview centred across the widget with its bottom on the widget's middle and
  the sheet 20 points under it, against the preview's start, middle or end depending on where
  the widget is on the screen; in landscape the two side by side across the middle of the
  screen, the sheet first when the widget is on the right; both held 20 points inside what the
  screen shows;
- an action at least 43 points tall, 15.5 points in from its start and 17.5 from its end, a
  16-point label in the label colour, semibold for the default action and red for a destructive
  one, an optional 21-point icon at its end in the same colour, greyed (`0xFFDDDDDD`,
  `0xFF3F3F40`) while it is held;
- a tap on the dimmed screen, Back or Escape closing the menu.

## Design

The open state lives in the application, as every menu's does here: a
`CupertinoContextMenuState`, closed or open over a box, and one message carrying the new state.
The box is the widget's own on the window. The widget records the box it was painted in, and
the long-press opener, which the frame keeps past the tree it came from, reads it when the hold
fires. A widget never painted opens over the point that was held. The widget answers
`on_long_press` as well as the pointed form: the walk registers a hold target only for a widget
that answers it.

While the menu is open, the widget's place on the page is an empty box of the same size, and
the widget itself is moved into the menu, as the reference hides it while its route shows it.
Nothing has to be built twice, so the widget needs no builder. `preview` replaces it there with
something else, at its own size.

The open menu is a centred overlay as large as the window, over the overlay scrim, so it gets
the modal's focus trap, Back and Escape. Inside it a `CustomMultiChildLayout` places the preview
and the sheet with the reference's delegate. A default preview is laid out at the widget's size
and scaled about its centre by a `Transform`, so the delegate positions it by its scaled size,
as the reference's does. The window-sized layer sends the close message for a tap that nothing
on it claims. The sheet's surface is opaque to presses, so a tap between two actions does not
close the menu.

The action lives in its own module, as the reference's does. An action with no message is the
reference's disabled one, so it has no `enabled` flag. The menu's own flag is honoured
structurally: a disabled menu never builds its layer or its sheet.

## Left out

- The animations: the widget growing while it is held before the menu opens, the preview
  moving from the widget's box to its place, the sheet growing out of the preview, and the
  reverse on closing. The menu appears and goes at once.
- Dragging the preview to close the menu, and the sheet shrinking as it is dragged.
- The shadow under the preview at the end of the opening animation.
- A secondary click opening the menu: the reference opens it by a long press only.

## Tests

- Unit (`cupertinocontextmenu.rs`): where the sheet hangs (start, middle or end); how far the
  preview may grow; the portrait and landscape layouts and the clamp to the screen; closed, the
  menu is its child; open, the screen dimmed, the widget drawn once, the 250-point sheet under
  the preview and the actions in order; an action's colour; a tap on the dimmed screen closing
  it, an action sending its message, its padding included.
- Shell (`cupertino_context_menu_tests`): a long press opens the menu over the widget's own box
  and shows the sheet; tapping an action sends its message; tapping the dimmed screen closes it.
