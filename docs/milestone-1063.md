# Milestone 1063: a frame from any thread

A 3D map or scene widget draws in a `GpuPass` and is fed by worker threads: a tile was decoded, a simulation went one
step further. Nothing public let such a thread ask for a frame. It had to change a state, so to build widgets again, or
to keep the pass `playing`, so to draw sixty times a second for nothing.

## What changed

- `frus::request_frame()`, from any thread: every window is drawn once more, and no widget is built.
- `GpuPass::version_from(Arc<AtomicU64>)`, and the same on `GpuCallback`: the version is read at each frame and not
  when the widget is built.

## What stood in the way

- **A layer kept from the frame before hid the new version.** A faded or transformed layer is shown again when its
  primitives are the same, and they are: only the number changed. It is now kept only when each GPU pass in it would
  draw what it drew last. A pass without a version runs in every frame that shows it, as the documentation says.
- **Only the main window was asked**, also for a new frame of a `Texture`. All of them are now.
- **A pass lost what it keeps when another window was drawn**: the end of a frame lets go of the passes it did not draw,
  and those of the other windows were among them. Each window has its own now, as it has its own layers.

## Decisions

- **One frame for many requests.** A request while one is waiting does nothing. The wait ends as a frame starts, before
  anything is read, so a change made while that frame is drawn asks for the next.
- **The version is read before the callback runs**, for the same reason.
- **The shell's own wakes are not gathered** with these: they may come with work for the interface's thread, on the main
  window.

## How it was checked

- Tests: requests from four threads make one frame, and one made during a frame is kept. A pass, alone and in a faded
  layer, with another window drawn between its frames: drawn once per version, its state made once.
- An application with two windows on Windows 11, a faded pass in each:

| What the thread did | Draws per window | Widgets built |
| --- | --- | --- |
| nothing, 3 s | 0 | 0 |
| 40 changes in 2 s | 40 | 0 |
| 100 000 changes at once | 1 or 2, the last one shown | 0 |
| 10 requests with nothing new | 0 | 0 |

## Not done

- A request draws every window, also one that shows nothing new.
- On Android, the web and Linux only the build was checked: the wake there is the one a new frame of a `Texture` uses.
