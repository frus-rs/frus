# Milestone 949 — The 3D cube in a list, run on the desktop, a phone and a browser

## Objective

Issue #220 asks that a widget can draw with its own GPU code. It is done when "an example draws
a spinning lit 3D cube in a widget inside a scrolling list, clipped correctly, with no CPU
readback, on desktop, Android and the web".

Milestone 792 gave the `GpuPass`, and milestone 844 gave it a depth buffer and multisampling.
It also added the example: the "3D in a list" page of `crates/frus-shaders`. Milestone 844 proved
the depth test, the multisampling and the clip with rendered tests on a desktop GPU. It also
said plainly that the page had not been run on a phone or in a browser, and that #220 should
stay open until it was. The stability audit (T-66) asked to settle it. This milestone runs it.

## Run

| Where | GPU | Result |
|---|---|---|
| Windows 11, in a window | Intel Iris Xe | turns, lit, depth-tested; cut by the list's bottom edge when scrolled |
| Edge, headless | WebGPU | turns, lit; scrolls with the list |
| Edge, headless, `navigator.gpu` removed | WebGL 2 (ANGLE, Direct3D 11) | turns, lit; scrolls with the list |
| Android 10 phone | Mali-G51, Vulkan | turns, lit, depth-tested; a row and the cube cut by the list's top edge, under the status bar |

On each, the page was opened through its own button and captured twice half a second apart (the
cube turns between them). The list was then scrolled (wheel messages to the window, the
browser's wheel through DevTools, a swipe on the phone) and captured again. Nothing is read back:
the pass renders into its picture on the GPU and the picture is composited like any layer.

The scripts that drove the runs (`cube_desktop.ps1`, `cube_web.py`) and their captures stay
outside the repository.

## The example, fixed

Running it showed two faults of the example's own, not of the pass:

- **The home page overflowed at the default window size** (800 × 600) by 156 pixels. The
  plasma was sized as the height minus 470, while the rest of the page needed about 626, so
  the three buttons, *3D in a list* among them, were below the window. The buttons now share a
  line (a `Wrap`, which breaks onto a second line on a narrow screen). The plasma takes the room
  left, measured by a `LayoutBuilder` rather than guessed.
- **Neither page kept clear of the system bars.** frus draws edge to edge on Android
  (milestone 898), and the example used a bare `Container`. The list scrolled under the status
  bar and the *Back* button sat on the navigation bar's buttons. Both pages now put their
  content in a `SafeArea`, and their background still runs under the bars. The full-screen
  plasma stays full screen.

## For #220

Every part of the issue's "done when" has now been seen working. The shapes the issue argued are
there:

- a picture the application renders into, composited like an image (`GpuPass`, milestone 792);
- a custom fragment shader on a rectangle (`AnimatedShader`, `ShaderMask`, milestone 792);
- textures produced elsewhere (`ExternalPass`, `TextureSurface`).

What is not there, kept from milestone 844:

- drawing inside frus's own render pass (the issue's "paint callback" shape). A pass runs in
  its own encoder, submitted before the frame;
- a storage-texture picture for compute output;
- the application owning the clear of its depth and multisampled targets, which costs bandwidth
  on tiled phone GPUs.

Whether those stay open under #220 or move to issues of their own is for the maintainers.
