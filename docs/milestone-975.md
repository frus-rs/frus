# Milestone 975 — Lottie animations checked against the reference player

Issue #304 asks for Lottie animations to be compared with the reference player. frus reads a
Lottie file with velato and draws each frame as its own paths. Until now nothing compared
those paths with what lottie-web draws.

## The check

- `scripts/lottie-frames/` is a small frus application. It shows each animation of a folder at
  four frames, a row of cells 160 logical pixels a side on white: the first frame, a third of
  the way, two thirds, and the last, each rounded to a whole frame.
- `build.rs` compiles in every `.json` of the folder `LOTTIE_SAMPLES` names. The animations are
  other people's files, so the repository does not keep them.
- `web/reference.html` lays out the same frames with lottie-web's SVG renderer
  (`goToAndStop(frame - ip, true)`). The page loads `lottie.min.js`, which the check copies in
  from wherever it was downloaded.
- `scripts/lottie-frames-check.py <site> <animations> <lottie.min.js>`:
  - serves the site together with the animations and the player;
  - opens both pages in headless Edge at scale 1;
  - compares them cell by cell, with the SVG checks' tolerance: fewer than 2 % of a cell's
    pixels may differ by more than 40 levels on a channel.
- `WEBGL=1` makes frus draw through WebGL 2. `KEEP=<dir>` keeps both screenshots and the cells
  that differ.

## Results

Six animations were used: lottie-android's snapshot assets (Apache-2.0) and lottie-web 5.13.0
(MIT). Edge 159 gave the same counts on WebGPU and on WebGL 2:

| Animation | Frames that agree | Why the others differ |
|---|---|---|
| HamburgerArrow | 4 of 4 | |
| code_invite_success | 4 of 4 | |
| simple_loader | 4 of 4 | |
| check_pop | 3 of 4 | a translucent stroke, blended in linear light |
| GradientFill | 2 of 4 | a translucent gradient blended in linear light; the even-odd rule |
| Masks | 0 of 4 | inverted and subtracted masks |

The comparison found two velato limits that `Animation::unsupported()` did not report, and one
it got wrong:

- **A gradient's own opacity.** velato draws a gradient fill or stroke at full opacity, whatever
  its `o`. frus now folds that opacity into the gradient's opacity stops when it reads the file:
  - it multiplies the stops the file has, or adds two at that opacity;
  - an animated opacity becomes animated stops, with the same keyframes, timing and easing;
  - over colours that are animated too, each colour keyframe takes the opacity at its time.

  After the fix, GradientFill's second frame differs only by the blending: each pixel is the
  reference's colour at 75 % opacity blended over white in linear light, to within one level.
- **The even-odd fill rule.** velato fills every shape non-zero. `unsupported()` now names it.
- **Mask modes.** velato clips to each mask's path in turn. That is right for one added mask, or
  for intersected ones. Masks that add up, subtract or differ, and inverted, faded or expanded
  masks, are drawn as plain clips. `unsupported()` now names each of these.

frus blends translucent colours in linear light, and the reference blends them in sRGB. A
translucent shape over white therefore comes out paler in frus. That is a design choice, so the
check reports those cells as different and they are not fixed here.

## Left

- The even-odd rule and the mask modes need velato itself to change.
- The phone: the grid is four cells wide, so it fits a phone's screen, but the reference player
  needs a browser beside it.
