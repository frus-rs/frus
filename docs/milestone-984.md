# Milestone 984 — Rows coming and going above the window move nothing in it

Milestone 983 gave `ListView::presence`: a virtualised list whose items animate in and out. It
left one case open. When a row folded away or unfolded **above** the window, the rows in view
moved.

- A row above the window is not built, so its extent stays what it was when it was last
  measured. While it folded nothing moved. When it went, every row after it took the index
  before, and the window jumped up by its height.
- A row arriving above the window took an index the list had no measure for. Every row after it
  moved down by the guess.

The reference's list does not do this: it lays out from the first child in view and corrects
its offset by what changed before it. So the rows on the screen stay where they are.

## What was there

Milestone 815 gave `ListView::hold_position` for a conversation built from the far end. The list
remembers the first keyed row in view (`RowAnchor`: its key, index and start). Next frame it asks
`find_child_index` where that row is now, and moves its offset by how far the row's start moved.
The record of measured extents (`ItemExtents`) is shifted by the difference in index. This
assumes that every change happens at the start of the list: messages arrive at the newest end.

A presence list breaks that assumption. A row may arrive or leave anywhere above the window,
several in one frame, and one leaving and one arriving can leave the anchor at the same index
while the extents before it changed.

## `follow_keys`

- `VirtualList` gains `row_keys: Option<Rc<[u64]>>`: the key of every row, in order, when the
  list knows them without building any row. A presence list knows them: each row is wrapped in
  `Keyed(serial)` by `present`, so its key is the hash of its serial. `PresenceRows` keeps that
  slice and replaces it only when the rows change, so a frame where nothing came or went hands
  over the same `Rc`.
- `ItemExtents` keeps the keys its extents were measured under. `follow_keys` compares them
  with the new ones. If they are the same (same `Rc`, or equal), nothing happens. Otherwise each
  extent moves to wherever its key now is: a row that arrived is unknown and takes the guess, and
  a row that went is forgotten. Then it finds the anchor row by its key and hands back where it
  is, with the start it had.
- The layout's existing code for milestone 815 does the rest: the anchor's start is computed
  again with the remapped extents, and the offset moves by the difference. A row of 20 that went
  above the window moves the offset by -20, and the rows in view do not move.
- `ListView::presence` turns `hold_position` on. As with any list that holds its position, a
  list resting at its start does not correct: what arrives there comes into view.

The cost is a comparison of the key slices on each frame (a pointer test while the rows stay
the same), and a map of the measured extents only on the frame when the rows change.

### Arrivals are not measured

`hold_position` measures items that arrive at the start before placing the window, up to a
limit. A presence row that arrives starts its entrance at size zero, so measuring it then would
record nothing. It is left unknown and counted at the guess. It is out of view, so its size there
only decides where the window sits. When the reader scrolls back to it, it is built at its full
height and measured like any other row.

## Checked

- `a_row_going_above_the_window_moves_nothing_in_view`: 50 rows of 20, scrolled to 300. Row 5
  is removed. Row 20 stays at y 100 on every frame while row 5 folds, and after it has gone. The
  offset ends at 280.
- `a_row_arriving_above_the_window_moves_nothing_in_view`: a row is inserted at index 5. Row 20
  stays put while it unfolds, and the offset ends at 320. Scrolled back to the start, the new row
  is at y 100 at its full height, with row 5 under it.
- The milestone 983 and 815 tests still pass.

## Left

- A kept-alive row out of view in a presence list is still found by index. `row_keys` could
  answer `find_child_index` as well. Done in [milestone 985](milestone-985.md).
