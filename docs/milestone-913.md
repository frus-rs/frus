# Milestone 913 — An Apple-style slider

Part of the Cupertino family in the stability audit (T-54). frus had the Apple-style button,
switch, navigation bar, tab bar, dialogs and activity indicator, but no slider: an app styled
for iOS had to use the Material `Slider`, whose track, thumb, halo and tap-to-jump all read as
Android.

## Objective

`CupertinoSlider`, matching the reference's in look and behaviour:

- a 176 × 44 box by default (`width` changes it), with a 2-pixel track 8 pixels in from each
  end, rounded by one;
- the part of the track the thumb has covered in the Apple-style theme's primary colour, the
  rest in the system fill, both overridable (`active_color`, `track_color`); mirrored in
  right-to-left;
- a white 28-pixel thumb (`thumb_color`) with the reference's three shadows and its hairline
  ring;
- only a press within 22 pixels of the thumb's centre starts a drag, and the drag moves the
  value by its own length, so a thumb grabbed off its centre does not jump. A press elsewhere
  does nothing;
- `range`, `divisions` (the value snaps; the thumb eases to each new value over half a second
  with the fast-out-slow-in curve, as the reference's does), `on_change`, `on_change_start`,
  `on_change_end`, `enabled`;
- the value announced as a percentage, as the platform's reader says it.

## Design

The widget is a leaf, like `CupertinoSwitch`. It needs no new mechanism in the shell:

- the drag uses the existing `DragMode::SlideThumb` (J650), with an inset of 22 (padding plus
  thumb radius), so the travel is the line the thumb's centre runs along, and an engage radius
  of 22, the reference's `hitTestSelf`;
- the eased move with divisions is the widget's animated value (`anim_target` at the value's
  fraction, half a second when there are divisions, none otherwise), which the paint reads;
- the left and right arrows move it a step (a division, or the reference's adjustment unit of a
  tenth), Home and End to the ends, so it can be used from a keyboard. The reference's slider
  is not focusable, but frus has no increase and decrease actions for a screen reader yet, and
  the keyboard is how the Material slider is reached without a pointer too.

`on_change_start` reports the value as it was before the drag, as the Material slider does. The
reference's render object reports its internal drag value before setting it, which is always
the start of the range; following that would be copying a bug.

## Alternatives weighed

- **Building it on the Material `Slider` with Apple shapes.** The slider's shape slots could
  draw the track and thumb, but the box (no halo inset), the default interaction, the
  percentage announcement and the animation all differ; a separate leaf of a few hundred lines
  is clearer than a slider configured into another one.
- **Dimming a disabled slider.** The reference draws a slider without a handler in full; so
  does this one. It is announced as unavailable and does not take focus.

## Left out

- The reference gives a haptic tick when a drag reaches either end on iOS. frus has haptics
  only for paged and wheel views, through the shell; a hook for dragged values is future work.
- The reference's mouse cursor on the web (a pointing hand) is not set.

## Tests

`frus-widgets`, `cupertinoslider::tests`: the box and the thumb's place, the track's two parts
and their colours (default and overridden), right-to-left, the three shadows and the ring, the
drag only engaging on the thumb and moving by its length (mirrored in right-to-left), the range
and divisions, the eased move, the arrows, and a slider without a handler.

`frus-shell`, `cupertino_slider_drag_tests`, through the driver: a drag starting 10 pixels off
the thumb's centre moves the value by its length, bracketed by start and end; a press off the
thumb, on the track or past it, sends nothing.

## On a phone

Checked on an Android 10 phone with two 300-wide sliders, one continuous and one of four
divisions, each gesture injected as one `input swipe`:

- a tap on the track moves nothing;
- dragging the thumb by half the travel reads 0.500; grabbing it 40 pixels off its centre and
  dragging 150 more reads 0.729, the drag's own length, with no jump;
- a drag starting on the track beside the thumb moves nothing;
- the divided slider dragged to 0.59 settles on 0.5, and dragged past its end stops at 1.
