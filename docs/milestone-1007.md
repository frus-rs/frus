# Milestone 1007: the performance panel and the semantics view, from the application

Issue #603 asks for an in-app frame-time graph and a semantics view for debugging. The
reference has a `PerformanceOverlay` and a `SemanticsDebugger`, and its application widget
turns them on with two switches.

frus has had a performance panel since milestone 676: what each frame costs, with a graph
of the latest 90 frames. Only `P` in `frus run` and DevTools could show it. The accessibility
tree could only be printed (`S`).

## The API

- **`Application::show_performance_overlay()`**, `false` by default, shows the performance
  panel. An application can now turn it on by itself, on a device with no terminal beside
  it.
- **`Application::show_semantics_debugger()`**, `false` by default, shows the semantics
  view.
- **`A` in `frus run`** turns the semantics view on and off, and DevTools does the same with
  `semanticsDebugger`, beside `performanceOverlay`.

The shell follows each answer when it changes, so a key can still turn a layer off while
the application keeps asking for it. The answer is read once a frame, like the other hooks.

## The semantics view

The view draws the nodes the platform is given, after layout, over the frame. It follows the
reference's debugger:

- each node is a white box, outlined in a colour picked from its place and level, so it is
  the same from frame to frame;
- a node's outline is thicker the higher it sits in the tree;
- inside the box, centred, are the node's label and what it is: `checked`, `unchecked` or
  `mixed`; `textfield`; `button`; `disabled`; `scrollable`; `adjustable`.

A control a screen reader cannot reach leaves no box, and a button with no label leaves a
box that only says `button`.

Each node is a layer of its own. Within one scene the renderer draws the shapes, then the
text, so a parent's words would otherwise show through its children's boxes.

It is drawn by the shell rather than by a widget around the application, so it shows the
exact tree the platform is given. Screenshots leave it out unless `overlays` asks for it, as
for the other debug layers.

## Not covered

- **Gestures.** Presses still reach the interface under the view. The reference blocks them
  and sends taps, long presses and swipes to the node's semantics actions instead. In frus a
  press on a node's box mostly does what that action would.
- **What the reference's debugger reads from data frus does not keep:** long presses as an
  action of their own, a missing text direction, and the tooltip apart from the label.
- **The raster and UI threads drawn apart.** frus draws on one thread. The panel's two
  graphs are the interface's work (build, layout, paint) and the drawing (encoding,
  submitting, presenting).
