# Milestone 931 — Lottie text animators

The stability audit's T-65 named two gaps in `frus-lottie`: sweep gradients and text animators.

## Sweep gradients: nothing to draw

A Lottie file has two kinds of gradient, linear and radial; the format has no sweep (conic)
gradient. velato, which reads the file, only makes the two. The branch in the renderer that
noted `"sweep gradient"` could not be reached from a file. It stays, commented as a guard for
a future velato, and the documentation no longer lists sweep gradients as missing.

## Text animators

Text layers were drawn since milestone 841, but their animators were ignored and named. An
animator is what makes kinetic type: letters appearing one by one, a word rising a letter at
a time, a colour sweeping through a title. Files with text use them often.

### What an animator is

An animator (`t.a[i]`) pairs a **range selector** with **properties**. The selector gives each
character a share from 0 to 1:

- a range from `s` (start) to `e` (end), shifted by `o` (offset), in percent of the count or by
  index, each of the three usually animated;
- counting characters, characters without spaces, words or lines;
- shaped: square (all inside, none outside, the edge character partly), ramp up, ramp down,
  triangle, round, smooth;
- eased by the ease high and low, smoothed (square only), and scaled by an amount.

Each character takes its share of each property: a position offset, an anchor, a scale, a
rotation, an opacity and a fill colour. The formulas are the reference player's.

### Design

velato knows nothing of text: `frus-lottie` already turned a text layer into a shape layer
before velato reads the file. With animators, the text becomes a group per character instead of
one set of outlines:

- `frus-text`'s outlined lines now also give their outlines **glyph by glyph**
  (`OutlinedLine::glyphs`), each with the bytes it draws and its advance. Glyphs are matched to
  characters through those bytes; a character turns and scales about the middle of its advance
  on its baseline.
- `animator.rs` reads selectors and properties, evaluates Lottie keyframes (eased by their
  Bézier handles, held, or in the old form with `e`), and gives each character its share and
  its pose at a frame.
- Each character's group has a transform, an opacity and a fill colour keyframed **once per
  frame** of the layer, in straight lines between frames. When nothing in the animators is
  animated, they are fixed values. Past 200,000 samples per property, frames are sampled every
  few, so a long text on a long layer stays bounded.

### Left out, and named by `Animation::unsupported`

- Expression selectors and the wiggly (random) selector: `"text animator selector"`,
  `"text animator randomness"`. The animator is left out; the text is drawn without it.
- The properties other than the six above: skew, tracking, the stroke's colour and width,
  hue/saturation/brightness, 3D turns: `"text animator property"`. The animator's other
  properties are still drawn.
- Text on a path, already named before.

## Verification

- Unit tests of the keyframe evaluation (linear, eased, held, the old form), the square range
  (inside, outside, the edge character partly, by index with an offset and an amount), the
  shaped ranges, the refused selectors and a character's pose.
- Paint tests on whole animations: a range whose start sweeps from 0 % to 100 % reveals "HHHH"
  two characters at half time and all four at the end; a ramp up lifts and reddens the last
  character most; a doubled character keeps its middle and its baseline; an expression selector
  and a skew are named while the rest is drawn.
