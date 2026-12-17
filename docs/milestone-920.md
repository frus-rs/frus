# Milestone 920 — An Apple-style sliding segmented control

Part of the Cupertino family in the stability audit (T-54), after the pickers (916 to 919).

## Objective

`CupertinoSlidingSegmentedControl`, matching the reference's:

- segments side by side on a track filled with the tertiary system fill, corners of 9 points,
  3 points of room either side and 2 above and below;
- every segment as wide as the widest one's content plus 10 points either side, at least 28
  tall, spread across the width the control is handed;
- a thumb under the chosen segment, a point wider than it on either side, corners of 7, white
  (dark grey in the dark), with the reference's two shadows and faint outline;
- the thumb sliding to a newly chosen segment on the reference's spring (stiffness 503.551,
  damping 44.8799, critically damped);
- one-point hairlines between segments, 5 points short of the top and the bottom, fading out
  beside the thumb;
- labels at 13 points, medium, semibold on the chosen segment, greyed on a disabled one; an
  unchosen segment's label fading to 0.2 while it is pressed;
- a tap choosing a segment; a drag carrying the thumb to the segment under the finger, shrunk to
  0.95 while held and anchored at the track's ends, and letting go choosing where it rests;
- disabled segments, which a tap ignores and a drag passes over; a momentary mode with no
  thumb.

## Design

The control is a composite whose root, the track, is a grid of equal columns with a one-point
gap: the grid's equal fractions give every column the widest content, which is how the
reference sizes its segments, and fill a width handed down. The track paints the fill, the
hairlines and the thumb; each segment is a child that lays out its label, takes its own tap,
fades while pressed and announces itself as a radio button with its place in the group.

The thumb's place is the track's animated value, in segments. A drag holds that value where the
finger puts it, a whole segment at a time, through the shell's value drag (the same path as the
switch's thumb), and letting go asks the track what that means: the segment it rests on. The
hairlines read the same value, so they fade as the thumb passes.

## Alternatives weighed

- **A row of flexible segments** in place of the grid: a row hugging its content gives each
  segment its own width, not the widest; equal segments would need the labels measured before
  layout.
- **Changing the choice on every segment the drag crosses**: simpler, but the reference only
  sends the choice when the thumb is let go, and an application saving on each change would
  save for every segment passed.

## Left out

- `proportionalWidth`: segments sized to their own content. The thumb is painted by the track,
  which knows the segments' places only when they are equal.
- A drag starting off the thumb moves the thumb too; the reference only presses the segment
  there and chooses it on release (the result is the same segment; the thumb's path differs).
- The chosen label's scale while the thumb is held, and the room reserved for the semibold
  label (the reference lays out both weights so the control does not widen by a pixel when the
  widest label is chosen).
- Arrow keys moving the choice within the group: each segment takes focus and Enter, as a
  button.

## Tests

`frus-widgets`, `cupertinoslidingsegmented::tests`: the thumb's box under the chosen segment and
its colours in the light and the dark; the hairlines fading beside it; right to left; the
segments sharing the track, their labels in their middles, and the control hugging its labels
at 32 tall; the label type and the disabled grey; taps, focus, the pressed fade and the
announcement; a drag passing over a disabled segment and letting go; the spring and the held
thumb's shrink anchored at the end; the momentary mode.

`frus-shell`, `cupertino_sliding_segmented_tests`: a tap on a segment chooses it, and a drag from
the first segment to the last sends nothing while held and the last one once let go.
