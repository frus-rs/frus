# Milestone 979 — Patterns and their references at fractional scales

Milestone 978 drew a pattern's tile once and repeated it, and the seams of issue #575 went away.
The phone check still failed the three patterns: 4,280, 1,890 and 1,198 differing pixels in
153-pixel cells, for at most 468. Part of that was frus, most of it the reference.

## Edges covered by quarters

The composite shader took 4 by 4 sub-samples per pixel and read the nearest texel for each. The
tile's texture is drawn 4 times finer than the screen, so its edges fall on texels and are hard:
an edge pixel was covered by 0, 1/4, 1/2 or 3/4. Along a row of blue squares on orange, the
squares' left edges should cover 0.31, 0.36 and 0.41 of their pixels; frus covered 0.25, 0.25
and 0.5.

Each sub-sample now reads the four texels around it and mixes them, wrapping across the tile's
edges as the nearest read did. The same edges now cover 0.31, 0.36 and 0.41. Against a browser
(headless Edge) the pattern in user space differs by 231 pixels instead of 542.

## A reference that drifts and mixes in sRGB

The references are resvg's pictures. At 153 pixels two things set them apart from frus that are
not faults of frus:
- **Tiles that drift.** resvg draws a pattern's tile into a bitmap of whole pixels: a tile 22.95
  pixels wide repeats every 23. By the fourth tile the edges are a fifth of a pixel off. That is
  why resvg differs from the browser by 4,440 pixels in the pattern in user space, more than frus
  ever did.
- **Edges mixed in sRGB.** frus covers an edge pixel by the area each colour covers and mixes the
  colours in linear light (milestone 437); resvg mixes them in sRGB. Where an orange square meets
  blue at a quarter's coverage, frus gives (221, 139, 122) and resvg (195, 139, 58): 64 levels
  apart. At scale 1 edges mostly fall on whole pixels and this hardly shows; at 2.55 every edge
  is fractional. The shapes picture was at 463 pixels for a limit of 468.

The `references` binary (`scripts/svg-pictures/src/bin/references.rs`) now draws each picture
`k` times larger and averages each `k` by `k` block in linear light: an edge pixel becomes the
area each colour covers, mixed in linear light, which is what frus draws. `k` is at least 8, and
large enough that every pattern tile is a whole number of pixels, so resvg's tiles no longer
drift: 40 for the patterns at 153 pixels. A picture with a filter keeps `k` = 1: a filter works
on the pixels of the drawing it is applied at, and a morphology drawn 8 times larger is not the
same filter: that way the morphology picture differed by 524 pixels at 160.

The three patterns are now compared with the reference laid on white in linear light, as the
desktop test has compared them since milestone 978: a pattern is a layer.

## Counts

Differing pixels, frus on the desktop against the new references. The desktop draws what the
phone draws, pixel for pixel (milestone 978), and what a browser draws at scale 1 (milestone
974).

| Picture | 153 pixels (at most 468) | 160 pixels (at most 512) |
| --- | --- | --- |
| shapes | 103 | 123 |
| strokes | 134 | 185 |
| gradients | 58 | 29 |
| groups | 48 | 81 |
| masks | 249 | 131 |
| blurs | 4 | 8 |
| shadow graph | 3 | 4 |
| clip shapes | 15 | 8 |
| clip transforms | 123 | 116 |
| clip in box units | 26 | 39 |
| mask groups | 58 | 29 |
| pattern in user space | 38 | 9 |
| pattern in box units | 278 | 0 |
| pattern overflow and stroke | 242 | 76 |
| blend modes | 24 | 35 |
| blend and transfer | 147 | 440 |
| morphology | 218 | 168 |

The pictures with a filter (blurs, shadow graph, blend and transfer, morphology) have the same
counts as before. The desktop test (`crates/frus-test/tests/svg.rs`) still compares with resvg's
own pictures at 160 pixels; it passes, the seam test of milestone 978 included.

## On a phone

On the test phone (scale 2.55, 153-pixel cells) `svg-pictures-check.py png` passes all 17
pictures: shapes 103, strokes 134, gradients 58, groups 46, masks 247, blurs 4, shadow graph 0,
clip shapes 13, clip transforms 124, clip in box units 25, mask groups 57, the patterns 36, 278
and 236, blend modes 23, blend and transfer 147, morphology 216. That meets the last condition
of #575, and the Android condition of #303.
