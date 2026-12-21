# Milestone 985 — A list whose items come and go finds its rows by key

Milestone 984 left one gap in `ListView::presence`: a row kept alive out of view was still found
by its index.

## The gap

A list keeps a row alive out of view (`keep_alive`, milestone 748) by remembering its key and
the index it was at. When the row is not walked in a frame, the list asks `find_child_index`
where that key is now:

- if the key is still there, the row is kept at its new index;
- if it is `None`, the row is let go, and what it held goes with that frame's sweep.

Without `find_child_index`, a kept row is assumed to be where it was. It is let go only when the
list becomes shorter than its index. The same lookup tells the list which row holds the focus
(milestone 858).

A presence list could not be given a correct `find_child_index` by its user. Its rows are keyed
by `present` with the serial the runtime gives each item, not with the item's own key, and only
the list knows the serials. So in a presence list:

- a row removed while out of view kept its state, under another index, until the list became
  shorter;
- a row kept out of view was held at the index it had, whatever came or went before it.

## The change

- `PresenceRows::index_of(key)` finds the row built with that key this frame, leaving rows
  included, in the key slice of milestone 984.
- `ListView::presence` installs `find_child_index` as that lookup. A row kept alive stays alive
  while its item is leaving, keeps its state at its new place when rows come or go before it, and
  is let go once its exit has finished. The focus follows its row the same way.
- `find_child_index` called on a presence list is ignored, and documented as such. The keys it
  would be asked about are the serials, which the caller cannot know.

## Checked

`a_presence_list_finds_its_kept_rows_by_key`: ten rows of 40 that keep their state, in a window
of 200. The list is scrolled to its end, and row `b` is removed while out of view.

- Its state stays while it leaves.
- It goes once the exit has finished.
- Scrolled back to the start, rows `a`, `c`, `d` and `e` show the states they were made with.
- Nothing else was disposed.
