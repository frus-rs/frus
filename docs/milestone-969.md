# Milestone 969 — the sliding segmented control keeps its width

Found testing J918, J919, J920 and J963 on a phone (Android 10). The Cupertino pickers and the
body-sensor permission behaved; `CupertinoSlidingSegmentedControl` did not: choosing a segment
made the whole control a few points wider or narrower, and everything centred beside it moved.

## Cause

The chosen label is semibold and the others medium, and each was measured in the weight it was
drawn in. Every segment is as wide as the widest label, so when the widest word turned bold the
control grew. The reference measures each label in the highlighted weight whichever it shows
(`sliding_segmented_control.dart:224-232`, an `IndexedStack` whose hidden child is the bold
copy), so its size never changes.

## What was done

- **`Widget::paint_theme_override`**: the theme a subtree is painted under, given the one it was
  laid out under; `None` by default. Only the paint walk swaps it in, after the node's own
  `theme_override`, so layout, hit testing and the relayout cache never see it. `Box<dyn Widget>`
  and the transparent wrappers forward it.
- **The segment's label** is a small node that lays its child out under the labels' type in
  semibold, and, when the segment is not chosen, paints it medium and centred in that room. A
  label is one widget, which cannot be built twice, so measuring a hidden bold copy as the
  reference does was not open; text is shaped again at paint time, so painting it in another
  weight costs nothing extra.

## Tests

- `choosing_a_segment_never_changes_the_width`: unsized, the track is the same rectangle with
  no segment and with each of four chosen, and an unchosen label's box is where and as wide as
  its chosen self's.
- `the_labels_are_thirteen_points_semibold_when_chosen` now reads the weights off the painted
  text, not off the widgets' themes.
- On the phone: the track stays at the same width across Time, Both, Timer and Pulse; tapping
  and dragging the thumb both choose.

## The rest of the phone pass

- **J918** `CupertinoDatePicker`: in time mode, 11 to 12 turns the day-period wheel to PM
  (12:41); with date and time, 11 PM to 12 AM keeps the date and turns to AM, and the date
  wheel goes from 27 February through the 28th to 1 March 2026. The picker is controlled: a
  screen that hands it a fixed time every frame keeps that time, as documented.
- **J919** `CupertinoTimerPicker`: the hour and minute wheels turn (1:05:30 to 2:07:30) and
  "hour" becomes "hours".
- **J963** body sensors: the system's question shows; Deny gives `Denied`, asked again it offers
  "don't ask again", which gives `Blocked`; Allow gives `Granted`, and the phone, which has no
  heart-rate sensor, then reports "the device has no such sensor". A permission revoked with
  `pm revoke` reads `Blocked` without a question, since the application remembers having asked
  and the system offers no rationale; a person never reaches that state.
