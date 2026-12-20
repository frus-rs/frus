# Milestone 982 — More windows than one, checked on Linux

Issue #218 is done when an example opens a second window from a button, both windows render
and receive input on their own, and closing one leaves the other running, on Windows, macOS
and Linux. Milestone 827 built the windows. Milestone 944 added `frus-examples/notes` and
checked it on Windows through UI Automation. This milestone checks the same example on Linux.
That leaves macOS, which needs a Mac.

## How it was driven

WSL (Ubuntu 24.04), WSLg, llvmpipe Vulkan. `frus run -d linux --no-hot` in a copy of the
example. Under WSLg a frus window goes through X11 (milestone 843).

- **The main window** was driven through DevTools (`POST /api`): `find` gave the buttons with
  their boxes, and `tap` pressed them. DevTools answers for the main window only.
- **The other windows** were driven through X11 with a small throwaway program on x11rb:
  - it listed the top-level windows with their titles and boxes;
  - it clicked and typed through the XTest extension;
  - it asked a window to close with `WM_DELETE_WINDOW`, as the title bar's close button does;
  - it read each window's pixels.

## What happened

| Step | Result |
|---|---|
| start | one X11 window, "Notes", 480×640 |
| "Open in a window" on the first two notes | two more windows, "Groceries" and "Ideas" (420×480 each); their buttons in the list now say "In its window" |
| the three windows' pixels | each draws its own content: the list, and each note's title and text fields with Delete and Close |
| click in Groceries' title field, then type | the field takes focus; each letter typed renames the window ("Groceries a", "Groceries ab"…) and the note in the main window's list |
| click in Ideas' note field, then type `xyz` | the letters land at the end of that note; Groceries is untouched |
| Ideas' Close button | that window closes (`window "note-2" closed`); Groceries and Notes stay |
| Groceries' title-bar close (`WM_DELETE_WINDOW`) | that window closes (`window "note-1" closed`); Notes stays |
| afterwards | the main window still answers DevTools, its three buttons say "Open in a window" again, and the list shows the renamed note |
| `q` | `frus run` ends |

## An open question

While a keystroke renamed the window, the synthetic typing lost or doubled letters:

- several letters sent in one go: only the first arrived;
- with X focus set again before each key: every letter arrived twice.

In the note field, where typing does not rename the window, the same typing arrived exactly
once. The driver set X focus directly, without the window manager, and WSLg's manager may move
it when a title changes. So this is probably the driver, not frus. It still needs checking with
a real keyboard on Linux. Milestone 944 set the field's value through UI Automation on Windows,
so no keystrokes were sent there either.

## Left

- macOS, the other part of #218's "done when".
- Typing into a field that renames its window, with a real keyboard on Linux (see above).
