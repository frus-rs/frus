# Milestone 997: grouped and decorated slivers

Issue #599. A `CustomScrollView` piece could be a box, a list, a grid, padding, a fill or a
header, but pieces could not hold other pieces. So three common layouts had no way to be
built:

- a section whose sticky header stays only while its own rows scroll by;
- two lists side by side;
- one card drawn behind a whole list.

This milestone adds the reference's sliver groups and its decorated sliver, ported from
`rendering/sliver_group.dart` and `rendering/decorated_sliver.dart`.

## The API

- **`SliverMainAxisGroup`** runs several pieces one after the other as one section.
- **`SliverCrossAxisGroup`** lays several pieces side by side.
- **`SliverCrossAxisExpanded::new(flex, sliver)`** gives a piece its share of a cross-axis
  group. Outside a group it changes nothing.
- **`SliverConstrainedCrossAxis::new(max, sliver)`** holds a piece to a width (a height, in
  a view that scrolls sideways).
- **`DecoratedSliver::new(decoration, sliver)`** paints a `BoxDecoration` behind a piece, or
  in front of it with `.position(DecorationPosition::Foreground)`.

Each one turns into a `Sliver`, so the groups nest and take any piece, including each other.

## Along the scroll

`SliverMainAxisGroup` lays its pieces out as the view itself would:

- each piece is told how far into it the view has scrolled;
- each is told how much of the viewport the pieces before it paint over;
- each knows how far the earlier pieces scroll, and what part of the cache window falls in
  it.

Then comes the step that makes it a section. When the pieces paint past what is left of
the group, the reference pulls back every piece that does: a piece whose paint runs past
the group's end, and also, when the pinned pieces no longer fit, every pinned piece. So a
pinned header sits at the top while its rows pass, is pushed off by the group's end point
for point, and the next section's header takes its place.

What a pinned header keeps of the viewport (the reference's `maxScrollObstructionExtent`)
is now one function:
- a pinned header keeps its smallest extent;
- padding and the wrappers keep what their piece keeps;
- a main-axis group keeps the sum;
- a cross-axis group keeps the largest.

The nested scroll view's body uses it too, so a pinned header inside a group still counts.

## Across the scroll

`SliverCrossAxisGroup` shares the width out as the reference does:

1. A constrained piece takes its width first, up to what is left.
2. The rest is split among the other pieces by flex: 1 each, or what
   `SliverCrossAxisExpanded` gives.
3. Each piece is laid out in its share under the group's own scroll.
4. The group is the geometry of its longest piece.
5. A shorter piece that would paint past the group's end, such as a pinned header in a short
   column, is pulled back inside it.

Down the screen, the pieces follow the reading direction: in a right-to-left layout the
first is on the right. The reference places them from the left whatever the direction.
Here they follow the direction, as this repository's grids already do. A
`SliverConstrainedCrossAxis` outside a group sits at the start of the reading direction for
the same reason.

## The decoration

`DecoratedSliver` paints its decoration over the piece's whole scroll extent, across its
width:
- it starts where the piece starts, so the top corners scroll away with the first row;
- it ends where the piece ends.

Only the part in the viewport shows. Its start is held back by what a pinned header in the
piece keeps, so the header's part of the decoration stays under the header. The decoration
is painted only while the piece paints, and it takes no taps.

## Checks

Unit tests on offsets and paint order:
- `a_pinned_header_leaves_with_its_group` checks two sections at four scroll offsets:
  - the header at the top;
  - the header pinned among its rows;
  - the header half pushed off, with the next one under it;
  - the next one pinned.

  It also checks that a tap reaches a row.
- `a_cross_axis_group_shares_the_width` checks a 100-point constrained column, then 1 and 2
  flex shares of the rest, with the group as long as its longest piece. It covers a tap in
  the middle column and the order right to left.
- `a_short_piece_is_kept_inside_its_cross_group` checks a pinned header in a short column,
  pulled back at the group's end.
- `a_decorated_sliver_paints_its_whole_extent` checks:
  - the whole extent painted behind the rows;
  - it scrolls with them and is gone after them;
  - in front of them when asked;
  - no taps taken.
- `the_shares_follow_the_reference` checks a constrained piece wider than what is left, and
  the flex shares.

Goldens:
- `sliver_groups_sections` shows a contact list scrolled so that one section's letter is half
  pushed off by the end of its card, with the next letter and card right under it;
- `sliver_groups_columns` shows a 100-point column of letters beside a card of names.

The example `cargo run -p frus-demo --example sliver_sections` shows:
- two columns side by side (an index and a card of recent names);
- a contact list in sections, each with a letter that leaves with its names, over one
  rounded card per section.
