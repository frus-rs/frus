# Milestone 976 — frus's copy of velato: fill rules, mask modes, gradient opacity and highlight

Milestone 975 compared frus's Lottie frames with lottie-web and found differences that came
from velato, the crate that reads Lottie files and evaluates their frames. J975 worked around
one of them (a gradient's opacity) in frus-lottie and named the others in
`Animation::unsupported()`. This milestone fixes them where they are.

## The copy

`crates/frus-velato` is velato 0.12.0, imported as `velato`. frus-cosmic-text is the same
arrangement for cosmic-text. The crate keeps velato's licence files and `AUTHORS`. Each change
is marked `frus` and listed in the crate's README. The vello backend is left out: frus draws
through `RenderSink` and never used it, so the copy depends only on kurbo, peniko and serde.

## What changed

- **Fill rules.** A fill or gradient fill keeps its rule, and `RenderSink::draw` receives it.
  frus-lottie fills the path with it.
- **A gradient's own opacity** is read like a flat fill's. The J975 workaround in
  `normalize.rs`, which multiplied the gradient's opacity stops, is gone: kept, it would have
  applied the opacity twice.
- **A radial gradient's highlight** places the focal point, as lottie-web does: the highlight
  length (in percent of the radius, kept within 99 %) along the highlight angle, measured from
  the start-to-end direction.
- **Masks.** velato clipped a layer to each mask's path and dropped the mask's mode, inversion
  and expansion. It even clipped to masks whose mode is none. Now:
  - masks that only clip are still clips, so the common case costs no more than before;
  - other masks are drawn after the layer's content, which is isolated for them. The coverage
    starts empty, or full when the first mask subtracts or intersects. Each mask adds its
    coverage, takes it away (`DestOut`) or intersects it (`DestIn`), at its opacity;
  - an inverted mask covers the composition's rectangle less its path;
  - an expansion adds a round-joined band twice its width along the edge, and a contraction
    takes that band away.

## Tests

- frus-velato: what a mask keeps of the file (`tests/masks.rs`), and velato's own tests.
- frus-lottie: a radial gradient's focal point and an even-odd fill, read from the painted
  primitives.
- frus-test, rendered on the GPU and read back:
  - an even-odd fill leaves a hole where its paths overlap;
  - two added masks show what either covers;
  - a subtracted mask cuts a hole, first or after an added one;
  - an inverted mask shows what its path leaves out;
  - a mask at half opacity shows half the layer;
  - expansion and contraction move the edge.

## Against the reference player

`scripts/lottie-frames-check.py` with the same six animations, in Edge on WebGPU and on WebGL 2:

| Animation | J975 | J976 |
|---|---|---|
| HamburgerArrow | 4 of 4 | 4 of 4 |
| code_invite_success | 4 of 4 | 4 of 4 |
| simple_loader | 4 of 4 | 4 of 4 |
| GradientFill | 2 of 4 | 3 of 4 |
| check_pop | 3 of 4 | 3 of 4 |
| Masks | 0 of 4 | 0 of 4, with the non-inverted row agreeing |

- **GradientFill**: the last frame (a radial gradient with a highlight, filled even-odd) went
  from 8072 differing pixels to 373.
- **GradientFill frame 1 and check_pop frame 1** are translucent colours blended in linear
  light, frus's design choice.
- **Masks** differs only in its inverted masks, where lottie-web's SVG renderer is the one
  that is off:
  - it builds an inverted mask from the composition's rectangle in the layer's own space, so
    for a layer that is not at the origin the rectangle misses the content, and the mask acts
    as if it were not inverted;
  - lottie-web's canvas renderer, After Effects and lottie-android, where the file comes from,
    all invert in the composition's space, as frus now does;
  - the row without inverted masks agrees: 62 to 83 differing pixels in a cell, which is
    antialiasing.

## Left

- `frus-velato` has to be published to crates.io before the next release, as frus-cosmic-text
  does.
- The phone: the reference player needs a browser next to it.
