# Milestone 930 — SVG patterns

The first part of the stability audit's T-64: SVG pictures could not draw patterns, and a shape
filled with one was left out.

## Objective

A `<pattern>` is a tile of shapes repeated over whatever it fills, the way a checkerboard, a
hatching or a dotted background is drawn in an icon or an illustration. The goal is to draw it as
the reference renderer does: in any units (`userSpaceOnUse`, or fractions of the shape's box), with
a `viewBox` fitting the content into the tile, a `patternTransform`, and on a fill or a stroke.

## Alternatives weighed

- **Draw the tile into a bitmap and repeat the bitmap**, as the reference renderer does. That
  needs a repeating image fill in the renderer, at a resolution chosen when the picture is
  painted, and loses what makes frus's SVG worth having: shapes that stay sharp at any size.
  The reference's own pictures show the cost: a tile 25.6 pixels wide is drawn into 26 and
  repeats every 26, drifting a pixel every few tiles.
- **Repeat the tile's vectors.** Chosen. Each place the tile meets the shape gets a copy of its
  shapes, moved by the period; the copies sit in one layer cut to the shape. It is exact at any
  size, and it reuses what the crate already draws: groups, clips, gradients and the rest work
  inside a tile as anywhere.

## Design

`pattern_fill` builds the shape's layer when its fill or stroke is a pattern. The tile is placed
at the pattern's `x` and `y`, through `patternTransform`, in the shape's coordinates. The shape's
bounds are taken back into the tile's coordinates to find which tiles meet it, and each of those
gets the tile's items moved to its place.

- **What a tile draws past its rectangle is cut off.** When the content stays inside (most
  patterns), the copies go straight into the shape's layer. Otherwise each copy is cut to its
  tile. An axis-aligned tile is cut with the scene's clip rectangle, which has a hard edge: two
  soft-edged cuts side by side let the background show through as a thin seam. A turned tile is
  cut along its outline.
- **The parser's late fit.** When the content is in the shape's box units, or has a `viewBox`,
  the parser fits it to the tile once it knows the shape. It wraps the content in a group with
  that transform, but does not update the absolute transforms inside, which are what this crate
  reads. Such a wrapper is recognised (its children's absolute transforms lack its own) and its
  content is taken through its transform.
- **A limit.** A shape may hold at most 4,096 tiles and 20,000 copied shapes. A finer pattern is
  a texture: it is left out and named `"pattern"` by `Svg::unsupported`, as every pattern was
  before.

## Verification

- Three pictures against the reference renderer in `frus-test`: a checkerboard straight and turned
  by `patternTransform`; a pattern in the shape's box units and one with a `viewBox`; a tile whose
  content overflows it, also painting a stroke. Each tile is a whole number of pixels on the
  canvas, so the reference's bitmap does not drift. Before the hard-edged cut, the third showed
  seams between the tiles.
- Unit tests: the copies of a tile land at its period from the tile that holds the shape's
  corner, all in one layer cut to the shape; content in the shape's box units is fitted to it.
  With the wrapper's detection turned off, the second fails.

## Left out

- The remaining filter primitives of T-64 (lighting, turbulence, convolution, displacement,
  morphology, component transfer, arithmetic compositing).
- A seamless cut for turned tiles whose content overflows them.
