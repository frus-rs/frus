# Milestone 932 — SVG blend modes and component transfers

More of the stability audit's T-64, after patterns (930): what the SVG crate could draw with the
layers it already has, but did not.

## Objective

Three things were left out of SVG pictures and named:

- a group's **`mix-blend-mode`** (`"blend mode"`), which design tools export for shading and
  tints;
- **`feBlend`** in any mode but `normal`;
- **`feComponentTransfer`**, often a plain fade (`feFuncA type="linear"`) or a channel scaled and
  shifted.

frus's scene already has layers that meet what is under them by every separable and
non-separable blend mode, and colour matrices. None of the three needs anything new from the
renderer.

## Design

- **Group blend modes.** The group becomes a layer whose blend is its mode. CSS blends in sRGB,
  and so do frus's layers, so it is drawn whatever the picture's colour settings. A picture
  holding such a group is painted in a layer of its own, so that it blends with its own content
  and not with the application drawn under it, as a picture does in a browser. A picture embedded
  in another is isolated the same way. A picture without one is painted as before, with no
  extra layer.
- **`feBlend`.** The second input, then the first in a layer blending by the mode. Filters mix
  in linear light by default, and frus's layers meet in sRGB, so a blend other than `normal` is
  drawn only when the filter asks for sRGB, as `atop`, `xor` and `lighter` already were.
- **`feComponentTransfer`.** A colour matrix when every function is a straight line:
  `identity`, `linear`, `gamma` with an exponent of 1, a `table` of one or two values, a
  `discrete` of one. The matrix is diagonal, one scale and shift per channel. In linear light it
  follows the colour matrix's rule: colour channels kept or set to a constant, alpha anything.
  So the common fade is drawn in any space.

## Verification

- Two pictures against the reference renderer: four circles over a gradient with `multiply`,
  `screen`, `difference` and `darken`; a square multiplied with a flood and one whose channels
  are transferred, all in sRGB. With the blend modes switched off, both fail, by thousands of
  pixels.
- Unit tests: a blended group is a layer with its mode inside one layer around the picture, and
  a plain picture gets none; a multiply in linear light and a transfer by a power are named
  `"filter"`; an alpha fade in linear light is drawn.

## Left out

- Blends and component transfers that mix colours in linear light: frus's layers meet in sRGB.
- Transfers by a table of more than two values, by steps, or by a power.
- Lighting, turbulence, convolution, displacement, morphology and arithmetic compositing,
  which need new GPU filters.
