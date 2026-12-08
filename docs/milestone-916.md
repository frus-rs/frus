# Milestone 916 — An Apple-style picker

Part of the Cupertino family in the stability audit (T-54). The audit asks for the text field,
the picker and the slider first; this is the picker.

## Objective

`CupertinoPicker`, matching the reference's:

- rows built by index, each `item_extent` tall, centred, in the theme's picker type (21 pixels,
  −0.6 apart, the label colour);
- a cylinder 1.07 times the picker's height across, the rows packed 1.45 times tighter than a
  plain wheel's (`squeeze`), and everything outside the middle row's band at 44.7 % opacity;
- a grey band across the middle row (`CupertinoPickerDefaultSelectionOverlay`): the tertiary
  system fill, inset 9 from each capped end with 8-pixel corners there, each end uncappable so
  pickers side by side share one band; a widget of the caller's in its place, or nothing;
- a fill behind the wheel (`background_color`);
- a tapped row chosen, the wheel gliding to it;
- the settling, the fling, the looping, the haptic tick per row and the screen reader's
  adjustable control, all `ListWheel`'s.

## Design

The picker is a `ListWheel` with the platform's numbers, in a stack with the band laid over
the middle row and letting taps through. The rows inherit the picker type from a
`DefaultTextStyleTransition` round the wheel. Each row is wrapped in a `GestureDetector`
sending `on_selected(i)`: the picker is controlled, so the application choosing the tapped
row is what brings it to the middle, through the glide a changed `selected` already gets.

`ListWheel` needed three things.

- **The reference's turn.** A row's angle followed the arc length (`flat / r`), so at the
  viewport's edge a row had turned less than the cylinder's outline there, and the wheel fell
  short of its window. The reference turns a row at the edge exactly to the outline
  (`asin(1 / diameter ratio)`), and the angle grows linearly with the flat distance; frus now
  does the same. Near the middle an unsqueezed wheel's rows sit a little apart, as the
  reference's do; a squeezed one packs them.
- **Squeeze**: the angle divided by it, so more rows are in front; the walk lays out rows up to
  the new `WheelGeometry::horizon`.
- **Dimming outside the band.** The reference paints every row at the dimmed opacity, and the
  rows touching the band again clipped to it at full opacity; frus does the same with the row's
  layer pushed twice, clipped to the band and to the side past it. A wheel dimmed this way does
  not also fade its rows by the cosine of their angle, the stand-in the plain wheel keeps for the
  taper an affine cannot draw.

## Alternatives weighed

- **Keeping the arc-length turn and only adding squeeze.** Less churn, but every picker would
  show fewer rows than the platform's and its rows would not reach the window's edges; the
  difference is plain side by side.
- **Dimming each row by its distance from the middle.** One layer per row, but a row half in
  the band would be half bright all over rather than bright where it is in the band, which is
  what the eye follows as the wheel turns.
- **A `Vec` of child widgets, as the reference's default constructor takes.** Rows are built on
  demand and widgets are not `Clone`, so a list would have to be consumed once; the builder is
  the reference's `CupertinoPicker.builder` and serves both.

## Left out

- The magnifier (`useMagnifier`, `magnification`): off in the reference's picker by default.
- `offAxisFraction`: the wheel tilted sideways, used by the date picker's columns; it comes with
  that picker.
- A scroll controller: frus pickers are controlled by `selected`.

## Tests

`frus-widgets`, `wheel::tests`: the turn at a sixth of the viewport and at its edge, the
horizon, squeeze packing rows and moving the horizon, rows dimmed outside the band (the ones
touching it drawn whole within it, everything else at the dimmed opacity and no fade), a wheel
of three thousand rows building only what is in front. `cupertinopicker::tests`: the band's
colour light and dark, corners, inset and place; an uncapped end, left to right and right to
left; the rows in the picker type, the chosen one bright and the others dimmed; the adjustable
control; a replaced band, none, and a background.

`frus-shell`, `cupertino_picker_tests`: through the driver, a tapped row is chosen and comes to
the middle, and a drag still turns the wheel.
