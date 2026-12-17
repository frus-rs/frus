# Milestone 921 — An Apple-style grouped list

Part of the Cupertino family in the stability audit (T-54), after the sliding segmented control
(920).

## Objective

`CupertinoListSection`, `CupertinoListTile` and `CupertinoListTileChevron`, matching the
reference's:

- an **edge-to-edge** section, as in the Settings app: 22 points of room above, a header in
  13-point grey 20 points in, the rows across the whole width with a hairline above and below
  them and 8 points of room under them, a footer in the same grey;
- an **inset grouped** section, as in Notes and Reminders: the rows on a card with 10-point
  corners, 20 points in from either side, 20 points below the top (none under a header) and
  10 below; a 20-point bold header 16 points down, and a footer in the body text;
- the section on the grouped background and its card on the secondary grouped background (white
  in the light), both following the dark theme;
- one-device-pixel hairlines in the system separator colour between rows, starting where a
  tile's text does: 20 + 44 points in edge to edge and 14 + 42 inset when the rows carry a
  leading icon, 20 and 14 + 14 when they do not;
- a pressed row's grey cut to the card's corners, inset;
- a tile with a leading widget centred in a 28-point box (30 `notched`) 16 points (12) before
  the title, a title in the body text, a subtitle in the secondary label's grey at 12 points
  (14 notched, the title then semibold, and 16 points without a leading widget), additional
  information in the same grey 6 points before a trailing widget, each on one line cut short
  with an ellipsis;
- a tile at least 44 points tall (48 with a subtitle; 54 notched with a leading widget and 50
  without), 20 points in and 14 from the end (14 either side notched, 28 in without a leading
  widget);
- a tile that can be tapped turning the fourth system grey while held;
- the chevron in the second system grey, as large as the body text.

## Design

Both widgets are composites built when first laid out, so that the colours and text styles they
resolve come from the theme where they sit. The section is a column that stretches its children,
painted with the grouped background and taking the width it is offered, so that sections on a
page line up whatever their rows hold. Its rows go into a second stretched column painted as the
card, between hairlines that are their own small widgets one device pixel thick; a hairline
paints from its start inset to the end, mirrored in a right-to-left reading direction. The
header and the footer are given their text style through a theme tweak, so any widget can be one
and a `Text` that sets its own style keeps it.

A tile is a row at least as tall as the reference's, filling the width, its text column the one
part that gives way. Its padding is given as if left to right: a right-to-left frame is mirrored
as a whole by the layout, and resolving the leading edge by hand turned it round twice. A tile
with a tap greys while the shell reports it pressed, sends its message on a click, takes the
keyboard focus and is announced as a button; without one it does none of these.

Every measurement and colour the reference lets an application change is a builder method: the
margins, the background and card colours, the corners, the clipping, where the hairlines start
and their colour, the top margin; and on a tile the two background colours, the padding, the
leading box's side and the gap after it.

## Alternatives

A section taking a list of `ListTile`s from the other design language: its heights, padding and
type are not the reference's, and a row the section did not build could not tell it where its
text starts. Hairlines drawn by the card's paint between its children: the card would have to
know where its children ended up, which a paint is not told; a hairline widget is placed by the
layout like any row.

## Left out

- The reference keeps a tile grey until an asynchronous tap handler finishes; here the grey
  lasts while the finger is down, as messages are not awaited.
- The card is a rounded rectangle rather than the reference's rounded superellipse.
- `CupertinoFormSection` and `CupertinoFormRow`, which build on these, come next.

## Tests

- Unit (`cupertinolistsection.rs`): the inset card's place, colour and corners and its single
  hairline; the edge-to-edge hairlines, right to left, without leading icons and with a custom
  start and colour; the header and footer styles of both kinds; the four tile heights; the
  tile's slots, colours and sizes, notched and right to left; a given padding keeping its
  sides right to left, directional or physical; a tile with a tap answering,
  greying while held and taking a custom pressed colour, and one without staying inert; the
  chevron's grey in both brightnesses; the dark section.
- Shell (`cupertino_list_section_tests`): a tap along a row, even far from its title, sends its
  message once; a row without a tap and the header send nothing.
