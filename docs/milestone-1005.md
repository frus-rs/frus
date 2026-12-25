# Milestone 1005: text height behaviour

Issue #603 asks for the reference's `TextHeightBehavior`. A line height larger than the
font adds room above and below the glyphs of every line, half of the extra on each side.
Between two lines that room is the spacing a paragraph wants. Above the first line and
below the last, it is room the box carries for nothing. A heading with an open line height
then does not sit flush with the top of a card, and a label does not centre in a chip the
way its letters suggest.

## The API

- **`TextHeightBehavior`** has two fields, both `true` by default:
  - `apply_height_to_first_ascent`: whether the line height applies above the first line;
  - `apply_height_to_last_descent`: whether it applies below the last line.

  It has the constants `ALL` (the default) and `TRIM` (both off), and the builders
  `first_ascent(bool)` and `last_descent(bool)`.
- **`Text::text_height_behavior(b)`** sets it on one text.
- **`TextHeightBehavior::around(child)`** sets it on a subtree, as the reference's
  `DefaultTextHeightBehavior` does. It travels in `DefaultTextStyle`, as a new
  `text_height_behavior` field, merged like the others: the inner subtree wins, and a text
  that says something keeps its own answer.
- **Under them:**
  - `frus_text::half_leading(style)`: `(line height - (ascent + descent)) / 2`, from the
    font's metrics for the face the style resolves to, cached per font and line height;
  - `TextLayout::shifted(dy)`: a layout moved up or down, carets and hits included.

## What changes

Each edge turned off takes the style's half-leading away:

- **The box.** A single line's fixed height, and a paragraph's measured height, lose the
  half-leading at each trimmed edge. A line limit caps the lines first, then the trim
  applies.
- **The paint.** With the first ascent trimmed, the words are drawn higher by the
  half-leading, so they stay where they were relative to their letters.
- **The hits.** The layout a selection, a caret and a hit test read is shifted by the same
  amount, so the words are selected where they are drawn.
- **The baseline.** `text_baseline` loses the top trim too, so a row aligned on baselines
  still lines up.

A line height smaller than the font gives a negative half-leading: the glyphs reach past
their line, and turning an edge off gives the box back the room they need there. That is
the reference's behaviour too.

## Alternatives weighed

- **A field on `TextStyle`.** The reference keeps the behaviour off its text style, on the
  paragraph and on an inherited widget. `TextStyle` is a copied value read by every
  measurement, and a field there would join every measure cache key for a setting that
  concerns the box. The behaviour goes in `DefaultTextStyle`, beside the other box
  settings (alignment, wrapping, overflow, line limit).
- **Trimming from the glyphs' bounds.** The reference trims by the font's ascent and
  descent, not by the glyphs written. The same metrics are used here, so two texts in one
  style trim alike whatever is written in them.

## Not covered

- **`leadingDistribution`.** The shaper always splits the leading evenly above and below
  the glyphs, which is that setting's `even`. `proportional` would need the shaper to place
  the baseline differently.
- **`RichText`** keeps the full line box: its runs can mix sizes, and each would need its
  own half-leading.

## Tests

- frus-text: the half-leading grows by half of each extra pixel of line height and goes
  negative for a packed line; a shifted layout moves its carets.
- frus-widgets (`height_behavior_tests`):
  - each trimmed edge loses one half-leading from the box;
  - the words move up only when the first ascent is trimmed;
  - the selection layout moves with them;
  - a subtree hands the behaviour down, and a text's own answer wins;
  - a wrapped paragraph loses only its outer leading.
