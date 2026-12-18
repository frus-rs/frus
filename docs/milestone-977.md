# Milestone 977 — SVG pictures checked on a phone

Issue #303 asks for the common SVG features to match a reference rasterisation on desktop,
Android and the web. Milestone 974 checked the web and left Android: six 160-pixel cells do not
fit across a phone at its scale.

## Cells on whole pixels

The first attempt made each cell 160 physical pixels: 62.75 logical pixels on the test phone
(Android 10, 1080 by 2340 pixels, scale 2.55). All but two pictures failed, by 500 to 2,200
pixels, and the rows were out of place: the third began 2 pixels higher than it should.

frus lays out in whole logical pixels: the layout engine rounds every edge. At scale 2.55 a
logical pixel is not a whole number of physical ones, so a 62.75-pixel cell became 62 or 63,
and the rows stood at 160.65 and 318.75 physical pixels. Every edge fell between pixels and
differed from the reference by its antialiasing. That is how frus lays out, not a fault of the
pictures, so the grid now avoids it (`Grid::at` in `scripts/svg-pictures/src/lib.rs`):
- it takes the smallest whole number of logical pixels that is also a whole number of physical
  ones: 20 at scale 2.55, which is 51 pixels;
- the cell is the largest multiple of it under 160 physical pixels: 60 logical, 153 pixels;
- the top is the first multiple of it at or below the status bar: 40 logical, 102 pixels.

At scale 1 that is 160 pixels from the top inset, as before. The web check gives the same counts
as in milestone 974. The application prints the cell and the top to the log, and
`svg-pictures-check.py png` cuts the screenshot there, against references made at 153 pixels.

The application now has a theme without the system title bar. With a title bar, Android reports
a content area 56 dp shorter than the window, which the shell reads as a safe-area inset
(milestone 288): the top inset was 215 pixels instead of the status bar's 72.

## What it found

At 153 pixels, 14 of the 17 pictures agree with resvg on the phone:
- shapes 463 differing pixels (at most 468), strokes 362, gradients 102, groups 140, masks 96;
- blurs 4, shadow graph 0;
- clip shapes 184, clip transforms 158, clip in box units 158, mask groups 13;
- blend modes 10, blend and transfer 147, morphology 216.

The three patterns do not: 4,373, 1,718 and 1,147 pixels. To tell which side is wrong, the
three SVGs were also drawn by a browser (headless Edge) at 153 pixels. Differing pixels against
the browser:

| Pattern | frus | resvg |
| --- | --- | --- |
| in user space | 730 | 4,440 |
| in box units | 1,328 | 2,104 |
| overflow and stroke | 1,164 | 128 |

Both renderers are wrong at this size, in different ways:
- **resvg** draws a pattern's tile into a bitmap a whole number of pixels wide. At 153 pixels
  the tile is not a whole number of pixels, so the tiles drift: the checkerboard in user space
  is out of phase with the browser's by the end of the shape.
- **frus** draws a copy of the tile's shapes at each place it repeats. Where two copies meet
  between pixels, each covers part of the edge pixel and the background shows through. The
  result is a faint seam along the tile edges: white dots in the orange of the overflow
  pattern, pale lines in the checkerboard.

At scale 1 with 160-pixel cells (milestone 974, and the desktop test) the tiles meet on whole
pixels and neither shows. A browser draws the tile once into a bitmap at the screen's
resolution and repeats it, so its tiles neither drift nor show seams.

## Not done

- **Seams between pattern tiles.** Fixing them means drawing a pattern the way a browser does,
  as a repeated bitmap of its tile. The renderer has no paint for that yet: a fill is a colour
  or a gradient. That is a change of its own, #575. #303 stays open until it
  is done.
