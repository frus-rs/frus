# Milestone 980 — Lottie on a phone: motion paths, shape easing, and layers clipped to a path

Issue #304 is done when a set of real animations plays correctly at 60 fps on the test phone and
in the browser, compared frame by frame with a reference render: a loader, a check mark,
confetti, one with masks and one with gradients. Milestones 975 and 976 compared frus with
lottie-web in a browser. This milestone adds confetti to the set, fixes the two things it
showed, and runs the comparison on the phone. On the phone the grid did not survive: a fault in
how the compositor sized layers clipped to a path took it past 2 GB. That is fixed too.

## Confetti

The set had no confetti. lottie-ios's sample "Falling Confetti" (`Tests/Samples/Issues/
issue_769.json`, Apache-2.0) is five waves of precomposed noodles that fall, turn and shrink.
It failed two of its four frames in the browser, by 628 and 580 pixels for a limit of 512.

## Motion paths

The noodles fall along curves: each position keyframe carries spatial tangents, `"to"` leaving
it and `"ti"` arriving at the next, and the reference player moves the position along the cubic
curve they make. velato read the tangents and dropped them, so every position moved in a
straight line between its keyframes.

frus-velato now makes a position with tangents a `Position::Path` (`MotionPath`):

- the curve from each keyframe to the next is measured once, when the file is read, in 200
  straight pieces with the length up to each, as the reference player measures it;
- at a frame, the keyframe's easing gives the progress, and the progress is a fraction of the
  curve's length: the position moves along the curve at the pace the easing gives, not at the
  pace of the curve's parameter;
- keyframes without tangents still move in a straight line, and a position none of whose
  keyframes has tangents is the plain animated value it was.

## Shape easing

An animated path (`"sh"`) was interpolated linearly between its keyframes: velato computed the
easing and did not use it. A path now moves at its keyframe's easing, like every other property.
The confetti's paths are fixed, so this did not change its numbers; a test pins it.

## Motion tests

`crates/frus-velato/tests/motion.rs`:

- a position whose tangents make a U passes through the U's lowest point half way;
- handles bunched at one end of a straight line still give an even pace under a linear easing,
  because the progress is a length;
- a position without tangents moves in a straight line;
- an eased-in path has covered far less than a third of the way at a third of the time.

## In the browser

`scripts/lottie-frames-check.py`, Edge 159, with the same counts on WebGPU and on WebGL 2:

| Animation | J976 | J980 |
|---|---|---|
| HamburgerArrow | 4 of 4 | 4 of 4 |
| code_invite_success | 4 of 4 | 4 of 4 |
| simple_loader | 4 of 4 | 4 of 4 |
| confetti | | 4 of 4 (0, 326, 394, 0 pixels) |
| GradientFill | 3 of 4 | 3 of 4 |
| check_pop | 3 of 4 | 3 of 4 |
| Masks | 0 of 4 | 0 of 4 |

Before the motion paths the confetti's middle frames differed by 628 and 580 pixels. The cells
that still fail are the ones milestones 975 and 976 explain: a translucent stroke or gradient,
which frus blends in linear light, and inverted masks, which lottie-web's SVG renderer places
in the wrong space.

## On a phone

`scripts/lottie-frames/` builds for Android. At a scale like 2.55 its cells are laid out the way
the SVG pictures' are (milestone 974): 60 logical pixels, 153 physical, from the first line
below the top inset that falls on a whole pixel. The app prints where they are.
`lottie-frames-check.py phone <shot> <cell> <top> <folder> <player>` lays the reference player
out at that cell size in the browser and compares it with the phone's screenshot, cell by cell.

The test phone (Huawei STK-L21, Mali-G51, scale 2.55), against lottie-web laid out at 153
pixels a cell:

| Animation | Frames that agree | Differing pixels (at most 468) |
|---|---|---|
| HamburgerArrow | 4 of 4 | 14, 37, 44, 14 |
| code_invite_success | 4 of 4 | 45, 68, 83, 153 |
| simple_loader | 4 of 4 | 0, 0, 0, 0 |
| confetti | 4 of 4 | 0, 338, 382, 0 |
| GradientFill | 3 of 4 | 74, 4658, 276, 358 |
| check_pop | 3 of 4 | 42, 931, 94, 78 |
| Masks | 0 of 4 | 1366, 1384, 1377, 1377 |

The same cells pass and fail as in the browser, for the same reasons.

## Layers clipped to a path

The first time the grid was shown on the phone, the application was killed within seconds: its
memory rose past 2 GB, 1.2 GB of it graphics memory, while frus counted 386 MB of textures. Masks
alone took it there; the six other animations stayed at 310 MB.

frus-lottie clips every layer velato opens to a path (`ClipShape::Path`), and the compositor gave
any layer clipped to a path the whole target: a texture the size of the screen for its content,
another for its mask, and a multisampled pass over each. Masks paints 40 such layers a frame, so
its row of four held 160 pairs of screen-sized textures.

The compositor excluded them because a path is in absolute coordinates, and moving a layer into
a region of its own (`Primitive::translated`) moved its clip rectangle but left its path behind.
Now:

- `Primitive::translated` moves a layer's clip path with it;
- a layer clipped to a path has a region like any other: its clip, held to what it draws;
- its mask is drawn over its clip only, in whole pixels, and the composite reads it there. The
  mask's place travels in the draw's `radii`, which a path does not use.

The grid now holds steady at 162 MB on the phone, and draws the same pixels as before.

frus-lottie also stops making a mask where none is needed. velato isolates a masked layer, and
each of its masks, over the composition's rectangle. On the screen's axes that rectangle is a
clip rectangle, and the layer now gets one (`ClipShape::Rect`) instead of a path: no mask is
drawn for it. Masks playing four times over went from 74 to 35 ms a frame.

## Frames per second

A tap on the grid plays every animation once, in its first cell, over and over. frus's frame
statistics (`adb shell setprop debug.frus.frames 1`), two seconds at a time:

| Playing | Frames per second | Frame interval, median / 95th | Layers |
|---|---|---|---|
| Masks | 61 | 16.4 / 19.8 ms | 40 |
| confetti | 60 to 61 | 16.6 / 20.6 ms | 1 |
| the six others together | 60 to 61 | 16.5 / 19.9 ms | 1 |
| all seven together | 52 to 53 | 19.3 / 22.6 ms | 41 |

Each animation plays at the screen's rate, and so do the six without masks played together.
Masks's 40 layers are each a render pass of their own: with all seven playing, a frame takes
about 18 ms and misses one refresh in seven.

## Tests

- `crates/frus-gpu`: a layer clipped to a path has a region, alone or inside another, and its
  path moves with it.
- `crates/frus-lottie/tests/animations.rs`: a masked layer on the screen's axes is clipped
  without a mask.

## Left

- Each layer is still a render pass, submitted on its own. An animation with dozens of masked
  layers costs that many passes a frame; drawing several of them together is where the time
  goes.
- What `Animation::unsupported()` names: text animator selectors run by expressions or at
  random, a stroke's colour or width and 3D turns in a text animator, and text on a path.
