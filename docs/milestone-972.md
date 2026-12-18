# Milestone 972 — Lottie text animators skew and track

A Lottie text layer's animators moved, scaled, turned, faded and recoloured each character.
Two of their properties were named by `Animation::unsupported` and not drawn:
- skew (`sk`, with its axis `sa`);
- tracking (`t`).

Both are now drawn, with the reference player's formulas.

## Skew

Each animator gives a character its share of the skew and of the skew's axis. They go into the
character's group transform, which velato applies in the same order as the reference player's
matrix for a character: anchor, scale, skew, rotation, then position.

## Tracking

Tracking is room added after a character. It moves that character and every character after it
on its line, so it is worked out per frame across the whole line, not per character:
- Each character's own tracking is the animators' `t` times the share each gives it.
- Walking the line, a running sum moves each character. On a left-aligned line the first
  character adds nothing: the reference player skips tracking where the line's position is
  still 0.
- A right-aligned line is then moved back by its whole tracking. A centred line is moved back
  by half of it, and, as in the reference player, by another half of the animators' full
  tracking.

## Tests

- `skew_and_tracking_are_shared_out`: half of a skew and of its axis, and tracking summed over
  the animators.
- `skew_slants_each_character`: an `I` skewed by 30° leans. It gets wider by about tan 30° of
  its height, its top and bottom where they were.
- `tracking_spreads_the_characters_after_the_first`: with 20 units of tracking on `HHH`, the
  first `H` stays, the second moves 20 and the third 40.

The test that names undrawn animator properties now uses a stroke width (`sw`), which is still
not drawn.

## Not done

The stroke's animator properties and 3D turns, expression and random selectors, and text on a
path are still named by `Animation::unsupported`.
