# Milestone 897: the body keeps clear of the side bars

## Objective

Device finding (2026-12-06, Huawei STK-L21 in landscape). With three-button navigation, a
phone turned to landscape puts its navigation bar on one side of the screen. Every page of the
dio example drew its body under it: the end of each line of text, the right edge of the cards
and of the text field were hidden behind the navigation buttons.

## Why it happened

frus draws edge to edge, under the status bar and the navigation bar. The scaffold told its
body about the side insets (`MediaQuery::padding.left/right`) and left keeping clear of them to
the body, through a `SafeArea`. Scroll views pad only their two ends along the axis they scroll
(milestone 860), and a scroll view given a padding of its own does not add the insets at all.
So a page built in the ordinary way (a scaffold, a padded `SingleChildScrollView`, a column)
ended up under the side bar.

An application that does not draw edge to edge never has this problem on Android: the system
keeps the side bar's strip out of its window. Matching that by default is the point. Telling
the body and expecting each page to wrap itself in a `SafeArea` meant every page had this bug
until someone noticed it in landscape.

This reverses a default chosen in milestone 421, where the body was laid out full width and
only told about the side insets, as the reference's scaffold does. The reference can afford
that because an application that does not draw edge to edge never gets those insets on its
sides. frus always draws edge to edge, so the same default hid content. The old behaviour
stays available, and tested, under `extend_body_sides(true)`.

## What changed

The scaffold places its body **inside** the side insets, as it already did for the app bar,
the bottom bar, the footer and the floating button. The body is then told there is nothing
left to avoid on its sides (`padding.left/right = 0`), so a `SafeArea` inside does not pad a
second time. The background still runs edge to edge, under the bar.

- A navigation rail holds its own edge off, so on the rail's side the body is not inset again.
- Coordinates in the scaffold's layout are physical, like the insets, so right to left needs
  no swap. The test checks both directions.
- `Scaffold::extend_body_sides(true)` gives back the old behaviour for a map or a full-bleed
  image. The body is then told the side insets and handles them itself.

The dio home page's tiles also became `three_line()`. On a narrow phone a two-line tile cuts
its subtitle short with an ellipsis, by design, and the demo's subtitles are sentences meant
to be read.

## Tests

`scaffold::tests::the_body_keeps_clear_of_the_side_bars_unless_extended`: with insets of 30 px
on the left and 48 px on the right, the body spans exactly the space between them, left to
right and right to left. With `extend_body_sides(true)` it spans the whole width.

Checked on the device in both orientations: every dio page (home, echo, upload, cancel) shows
its content clear of the navigation bar.
