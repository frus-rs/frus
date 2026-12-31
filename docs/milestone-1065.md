# Milestone 1065: a window with nothing new is not drawn

`frus::request_frame()` (J1063) and a new frame of a `Texture` ask every window for a frame, since nobody knows which
one shows what changed. A second window with only text was then drawn sixty times a second beside a film.

## What changed

- A frame asked for that way is compared with the one on the screen. When they are the same, and each GPU pass would draw
  what it drew last, nothing goes to the GPU and nothing is presented.
- Two paints of a `GpuPass` that says its version are equal, whatever the time and the closure: the version tells. Its
  faded or transformed layer is therefore reused too. Before, only a paint cache around it could do that.

## Decisions

- **Only for frames asked for in case.** Any other frame is drawn as before: the window was uncovered or resized, or its
  owner wants it drawn. A window says so by a mark set with the request and taken as its frame starts.
- **A frame is kept only between two such requests.** The first is drawn and kept, by moving it: an application that never
  asks this way keeps nothing more in memory.
- **Not under X11.** The server forgets what another window covered, and asks for it as it asks for any frame, so a
  request at the same moment could leave a hole. Wayland, Windows, macOS, Android and browsers keep the picture.
- **The widgets are still painted into a list**, which costs little: what they read by themselves can only be known that
  way.
- **The depth format, its far value and the samples count with the version**: a pass that changes them is drawn again.

## How it was checked

A test in `frus-gpu`, and an application with a faded pass in the main window and a text in the second. A thread changes
the version 40 times in 2 s, then asks 10 times with nothing new.

| Where | Pass drawn, 40 changes | Main window presented, 10 empty requests | Second window presented, both |
| --- | --- | --- | --- |
| Windows 11 | 40 | 0 | 3, with 100 000 requests at once between |
| Linux, Wayland (weston 13) | 40 | 0 | 1 |
| Linux, X11 | 40 | 10, as decided | every request |
| Android 14 emulator | 40 | 0 | |
| Browser (Edge) | 40 | 0 | |

No widget was built. On Android nothing is drawn while the application is in the background, and the view is back with it.

## Not done

- macOS and iOS were not tried.
- In a browser the requests came from the page's own thread, not from a worker.
