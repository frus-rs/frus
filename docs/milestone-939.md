# Milestone 939: the remaining SVG filters

Audit item T-64 (#303). Patterns (J930), blend modes and straight-line component transfers
(J932) were drawn; every other filter primitive left its group unfiltered and named
`"filter"`: lighting, turbulence, convolution, displacement, morphology, arithmetic
compositing, and the colour operations that mix channels in linear light.

## Two ways in

**Morphology is a layer.** frus's GPU already had a dilate and an erode, for
`ImageFiltered`. `feMorphology` becomes a layer with one of them, its radii carried through
the group's transform and the screen's scale, under the rule a blur already follows: unequal
radii on a turned group are not a layer.

**The rest is a bitmap.** Those primitives work on pixels: a light computed from the alpha's
slope, noise, a kernel, pixels moved by another image's channels, `k1·i1·i2 + k2·i1 + k3·i2 +
k4`. Each would be a new GPU filter, and several take two inputs, which frus's layers do not.
The reference renderer of the parser frus uses (resvg) has all of them, in the right colour
space. So a group whose filter has no layer is drawn once, when the picture is parsed, by
`resvg::render_node`, and stands in the picture as a bitmap; the rest of the picture stays
vectors.

- The bitmap holds the group's filter region, with its opacity, clip and mask; only its blend
  with what is under it (`mix-blend-mode`) is left to frus's layer, as before.
- It is drawn where the group stands: `render_node` takes the group through its own transform
  only, so the transforms of the groups around it are brought in by hand. A turned group is
  drawn turned, its filter computed in its own axes as the reference renderer does.
- Fineness: 4 pixels per unit of the picture, at least 512 pixels along the picture's longest
  side (an icon's filtered group is not drawn coarse), at most 2048 pixels a side.
- tiny-skia's pixels are premultiplied; they are made straight for `ImageData`.
- A group holding text or a bitmap is not drawn that way: frus lays text out itself and the
  parser only sees placeholders, and the reference renderer is built without image decoders.
  Its filter is left off and named `"filter"`, as before.

What this costs:

- **Size.** resvg and tiny-skia's rasteriser add about 470 KB to a release build (measured on
  Windows, a program that parses a picture: 7.41 MB to 7.88 MB). An application with icons
  only should not carry that, so it is a feature: `bitmap-filters` in `frus-svg`, on by
  default there, and `svg-filters` in `frus` and `frus-widgets`, off by default like `svg`.
  Without it such a filter is named, as before.
- **Time.** Parsing the six filtered groups of the reference test picture takes 76 ms in a
  release build; without them, 1.4 ms.
- **No tint.** A bitmap keeps its colours, as an embedded PNG does.
- **Softness when enlarged**, past the bitmap's fineness.

## Morphology's cost decided the split

The first version drew morphology as a bitmap too. One unit test took 47 s: resvg's
morphology reads `(2r + 1)²` pixels for each pixel, and the radius in pixels grows with the
bitmap's fineness, so an icon with a dilate could stall the parse for seconds. Every other
primitive costs the same per pixel at any fineness. Hence morphology on the GPU.

The GPU's dilate and erode also changed. They read 12 taps a side, a step of radius / 12
apart, so a 4.8-pixel radius read at 0.4-pixel steps: blends of a pixel and the next, which
left a soft fringe where a dilated or eroded edge is hard. They now read whole pixels up to
the radius rounded, at their centres, as the reference does; past 12 pixels the step is whole
pixels larger. `ImageFiltered`'s dilate and erode get the same crisp edge.

## Resolution matters, as in browsers

Comparing with the reference at 160 pixels, the lit circle and the displaced square differed.
The bitmap itself matched resvg's own render pixel for pixel; the difference was the
resolution. Without `kernelUnitLength`, lighting takes the alpha's slope per pixel, and a
displacement samples per pixel, so both come out otherwise at another resolution, in the
reference renderer as in browsers. The test compares that picture at 512 pixels, the bitmap's
own fineness.

## Checked

- Unit tests (frus-svg): each of turbulence, convolution, diffuse lighting, displacement,
  arithmetic compositing and a linear-light blend is one bitmap at the filter region, moved by
  the group around it, at 51.2 pixels a unit for a ten-unit picture; colours come out straight;
  a gamma transfer, a linear-light colour matrix and an unequal blur on a turned group are
  bitmaps; a dilate and an erode are layers with their radii scaled; a filter over text is
  named; without the feature, a turbulence is named and the shape drawn unfiltered.
- Against the reference renderer, on the GPU (frus-test): all six pixel filters with vectors
  around them and one in a turned group, at 512 pixels; a ring dilated and a bar eroded, with
  unequal radii.
- frus-gpu's tests; clippy for Windows, Linux, the web and Android, with and without the
  feature; rustdoc.
- Not checked: a phone or a browser showing such a picture.
