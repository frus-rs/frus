# frus-velato

A copy of [velato](https://github.com/linebender/velato) 0.12.0, changed in the places listed
below. frus uses it to read Lottie animations and evaluate their frames. It is imported as
`velato` (`[lib] name`), so the code that uses it reads as it would with the original. The
licence is velato's own: Apache-2.0 or MIT, at your option. Both licence files are here, with
velato's `AUTHORS`.

velato's vello backend (`render_to_vello_scene` and the `vello` and `wgpu` features) is left
out. frus draws through `RenderSink` into its own scene and never used vello.

## What is changed, and why

Every change is marked `frus` in the source.

- **Fill rules.** velato filled every shape non-zero, whatever its rule (`"r"`). A fill or
  gradient fill now keeps the rule (`Draw::fill_rule`), and `RenderSink::draw` receives it. A
  stroke's outline is still filled non-zero.
- **A gradient's own opacity.** velato drew gradient fills and strokes at full opacity, whatever
  their `"o"`. The opacity, animated or not, is now read like a flat fill's.
- **A radial gradient's highlight.** velato kept the focal point at the centre. The highlight
  length (`"h"`, kept within 99 % of the radius) and angle (`"a"`, from the start-to-end
  direction) now place it, as the reference player does.
- **Mask modes.** velato clipped a layer to each mask's path in turn and dropped everything
  else about the mask. A mask now keeps its mode, inversion, opacity and expansion (`Mask`,
  `MaskMode`):
  - A mask whose mode is none is no mask. One without a mode adds.
  - Masks that only clip are still clips: the first adds or intersects, the others intersect,
    and none is inverted, faded or expanded.
  - Other masks are drawn after the layer's content, which is isolated for them, and kept where
    they cover it. The coverage starts empty, or full when the first mask subtracts or
    intersects. Each mask then adds its own coverage, takes it away (`DestOut`), or keeps only
    what it covers too (`DestIn`), at its opacity. Lighten, darken and difference add, as in the
    reference player.
  - An inverted mask covers the composition's rectangle, in the layer's space, less its path.
  - An expanded mask gains a band twice its expansion wide along its edge, drawn as a
    round-joined stroke. A contracted one loses that band.
- **Motion paths.** velato moved a position in a straight line between its keyframes, whatever
  their spatial tangents (`"to"`, `"ti"`). A position with tangents is now a
  `Position::Path` (`MotionPath`): a cubic curve to the next keyframe, measured in 200
  straight pieces, and the eased progress is a fraction of its length, as the reference player
  does.
- **Shape easing.** velato interpolated an animated path linearly, whatever its keyframes'
  easing. A path now moves at its keyframe's easing, like every other property.
- Two `chunks_exact` calls are `as_chunks`, and the animated `Brush` allows its large variant,
  for newer clippy.

## Updating

To move to a newer velato, copy its `src/` over this one and apply again each change marked
`frus`. Then run `cargo test -p frus-velato -p frus-lottie`, frus-test's `lottie` tests and
`scripts/lottie-frames-check.py`.
