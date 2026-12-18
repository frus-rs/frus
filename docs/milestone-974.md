# Milestone 974 — SVG pictures checked in a browser; no focus ring around a web application

Issue #303 asks for the common SVG features to match a reference rasterisation on desktop,
Android and the web. The desktop test (`crates/frus-test/tests/svg.rs`) compares frus with
resvg. Until now nothing compared the web.

## The pictures, shared

The pictures the web check uses are no longer written inside the desktop test: they are files,
`crates/frus-test/tests/svg/<name>.svg`, which the test reads with `include_str!`. There are 17,
each 160 pixels a side:
- shapes and fill rules;
- strokes with caps, joins and dashes;
- gradients;
- transforms with clips, and three more clip cases;
- masks, and masks over transformed groups;
- blurs, and a design tool's shadow graph;
- three patterns;
- group blend modes;
- `feBlend` with `feComponentTransfer`;
- morphology.

Text is left out (its fonts are not the same in a browser), as are embedded pictures and the
512-pixel bitmap filters.

## The check

- `scripts/svg-pictures/` is a small frus application: the 17 pictures in a grid, each in a cell
  160 logical pixels a side, on white. Its `references` binary writes resvg's picture of each, on
  white, or laid on white in linear light where the desktop test does that.
- `scripts/svg-pictures-check.py web <site> <references>`:
  - serves the site that `frus build web` made;
  - opens it in headless Edge at scale 1;
  - takes a screenshot and cuts it into cells;
  - compares each cell with its reference, with the desktop test's tolerance: fewer than 2 % of
    the pixels may differ by more than 40 levels on a channel.
- `WEBGL=1` hides WebGPU from the page before it loads, so frus draws through WebGL 2. The script
  reads which one drew from the canvas: a canvas drawn through WebGPU gives no WebGL 2 context.
- `firefox` instead of `web` does the same in headless Firefox, over WebDriver BiDi.
- `scripts/svg-pictures-webkit.mjs` takes the screenshot in WebKit, the engine of Safari, through
  Playwright. The script's `png` mode compares it.

## What it found

All 17 agree in every browser it was run in:
- Edge 159, through WebGPU and through WebGL 2;
- Firefox 161, headless, through WebGL 2;
- WebKit (Safari 27.2's engine, Playwright on Linux), through WebGL 2.

In Edge and Firefox the count of differing pixels for each picture is the same as on the desktop:
shapes 329, strokes 272, gradients 94, groups 158, masks 114,
blurs 8, shadow graph 4, clip shapes 127, clip transforms 170, clip in box units 210, mask
groups 19, patterns 445, 422 and 357, blend modes 8, blend and transfer 440, morphology 168.
In WebKit three counts are lower by 1 to 4 pixels. The differences are along edges, where the two
renderers' antialiasing differs.

The first run did not agree: 8 pictures had exactly 160 or 320 more differing pixels. Those were
the cells along the top and left of the page, and the extra pixels were a one-pixel frame
(#101010, white inside it) around the page. That frame was **the browser's focus ring around the
canvas**:
- the canvas has the focus from the start;
- it matches `:focus-visible` until the first click;
- its outline is `auto`.

So every frus application on the web sat in a thin dark and white frame when it opened. The shell
now sets `outline: none` on the canvas, beside its `touch-action` (`CANVAS_OUTLINE` in
`web_page.rs`). The application draws its own focus, around the widget that has it.

A swapped pair of references makes the check fail by about 8,900 pixels each, so a picture drawn
wrong is not lost in the tolerance.

## Not done

- **Android.** The test phone was not connected. Six 160-pixel cells do not fit across a phone
  at its scale, so the grid needs a layout that does before a screenshot can be compared. The
  script already compares any screenshot (`png` mode) with references made at the cell's size.
- #303 stays open for Android.
