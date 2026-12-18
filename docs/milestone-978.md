# Milestone 978 — A pattern drawn once and repeated

Issue #575: milestone 977 found faint seams in SVG patterns on a phone. frus drew a copy of the
tile's shapes at each place it repeats; where two copies met between pixels, each covered part
of the edge pixel and the background showed through. At scale 1 with whole-pixel tiles nothing
showed, so the desktop checks had missed it.

## The choice

Three ways were weighed:
- **Copies, overlapped by a hair.** Grows each copy so neighbours overlap. It hides the seam
  only where the tile's content is opaque at its edge, and doubles the coverage of translucent
  content there.
- **A bitmap a whole number of pixels wide**, as resvg does. The period is rounded to whole
  pixels, so the tiles drift: at 153 pixels resvg's checkerboard is out of phase with a
  browser's by the end of the shape (4,440 differing pixels).
- **The tile drawn once into a texture, repeated by the shader**, as a browser does. No seam
  and no drift: the repeat is computed per pixel, from the tile's exact period.

frus takes the third.

## How

`LayerFilter` gains `tile: Option<LayerTile>`. A layer with a tile holds the content of one
tile in its own space, at `rect`; its transform carries that space to the target, and its clip
and clip shape bound where it is repeated.
- The GPU compositor (`tile_entry` in `crates/frus-gpu/src/compositor.rs`) draws the content
  once into a texture of a whole number of texels per side. The size follows the tile's size on
  the target, four times finer when the texture limit allows it, then twice, then once.
- The composite shader repeats it: for each pixel it takes 4 by 4 sub-samples, carries each one
  back into tile space by the inverse transform, wraps it by `fract` into the tile and reads the
  nearest texel. A plain bilinear read was tried first: its sample grid did not line up with the
  turned tiles' edges, and at 580 pixels it left lines along them.
- frus-svg turns a pattern fill into such a layer: the tile's items, the tile's rectangle, the
  `patternTransform` and the shape's outline as the clip.

A tile does not merge with other filters: it is a different kind of layer. The limit of 4,096
pattern copies and 50,000 shapes, and the "too fine to draw" fallback, go away: a pattern costs
one texture whatever its size.

## A second bug on the way

`Primitive::scaled_xy` scaled a path by the average of its two factors, and so did a path clip
shape. Nothing scaled by two different factors before: the tile's texture does, as soon as the
tile is not square in texels. The tile's bars came out the wrong width on the phone, and a pale
bar showed in every tile. `Path::scaled_xy` now scales each axis by its own factor.

## Tests

`a_pattern_has_no_seam_between_its_tiles` (`crates/frus-test/tests/svg.rs`) paints a solid
pattern at 153 pixels, with tiles 3 by 3 units, 2.4 by 3 and turned by 30 degrees, and requires
every pixel inside to be the fill colour within 2 levels. It fails with the copies and with the
average scaling, and passes now.

A pattern is now a layer, and frus lays a layer on what is under it in linear light
(milestone 437). The three pattern tests at 160 pixels therefore compare with resvg's picture
laid on white in linear light, as the mask and blur tests do. Against the plain reference the
antialiased edges of the dots differed by their mixing space: 517 pixels with mesa, over the
limit of 512, and 422 on Windows. Against the reference in linear light the three patterns
differ by 9, 0 and 133 pixels.

## On a phone

On the test phone at 153 pixels the three patterns show no seam. The phone and the desktop
draw them alike, pixel for pixel. Differing pixels against the browser (headless Edge):

| Pattern | Copies (J977) | Drawn once |
| --- | --- | --- |
| in user space | 730 | 545 |
| in box units | 1,328 | 1,086 |
| overflow and stroke | 1,164 | 1,226 |

Against resvg they still differ by more than the check allows (4,280, 1,890 and 1,198 pixels).
For the first two that is mostly resvg's drift: resvg is further from the browser than frus is
(4,440 and 2,104). The other 14 pictures are unchanged.

## What is left

frus blends antialiased edges in linear light, a browser in sRGB, so the edges of circles in a
pattern differ by a level or two from the browser's. That is frus's choice for every shape, not
a pattern fault.
