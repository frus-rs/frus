# Milestone 1073: a captured mouse goes on through a real remote desktop

## Objective

Milestone 1072 puts the pointer back in the middle of the window, for the movement to go on. It was
tried with a client made for the trial. With a real one, Windows App on Windows, the leaps were gone,
but the movement stopped at the edge of the screen: 1366 pixels, its whole width.

## What was found

The trial changed its way at each drag, and counted how many times the far pointer went back when asked:

| The pointer while captured | Went back |
|---|---|
| hidden | 0 of 59 |
| transparent | 7 of 8 |
| visible | 18 of 18 |
| visible, not locked by winit | 29 of 29 |

This client leaves a hidden pointer where it is.

## Decision

- **On Windows the pointer of a captured mouse is transparent, not hidden.** Nobody sees it either way.
  It is so for every mouse, and not only for one that says where it is: that is known from its first
  movement only, and a session goes from the machine to a remote desktop and back.
- If the transparent pointer cannot be made, it is hidden as before.

## Checks

- Through Windows App, with the trial's own pointers: 488 pixels to the left in one drag with the
  transparent one, and 2085 on a screen 1366 wide with the visible one, both with no leap.
- Through Windows App again, with frus as it is now: ten drags, four of them longer than the screen is
  wide. The longest went 2937 pixels to the left and 2163 to the right without stopping, and the pointer
  was never seen.

## Not done

- Other clients, those of a phone or of a Mac, and virtual machines.
