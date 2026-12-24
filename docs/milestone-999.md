# Milestone 999: the reorderable list and the tree as slivers

Issue #600, second half. Milestone 998 gave a `CustomScrollView` piece the box modifiers.
This one gives it two widgets that already existed as boxes: the list whose rows can be
dragged into a new order, and the tree. Both now scroll along with the pieces around them,
and both build their rows only as they come into view.

## The API

- **`SliverReorderableList::new(count, build, on_reorder)`** has `count` rows built by
  `build(index)`. As with `ReorderableList`, `on_reorder(from, to)` carries the index the
  row ends up at. It takes `item_extent` when every row has the same length, and all of the
  box list's gesture and grip setters: `grab`, `axis`, `enabled`, `handle`, `handle_icon`,
  `handle_color`, `handle_icon_size` and `handle_width`. A row's key is the key of the
  widget `build` returns, so the rows should be wrapped in `keyed`.
- **`SliverTree::new(on_toggle)`** is the controlled `Tree`. The application passes the
  visible nodes, flat, with their depth. It has `on_select`, `selected`, `node` and
  `text_style`, as the box tree does.

## Shared, not copied

A sliver widget is the box widget's rows, laid out by a sliver list.

- **The reorderable rows.** `ReorderableList` and `SliverReorderableList` both make their
  rows through one function, `reorder_row`. That function builds the row, its content and
  its grip around one shared spec. The setters are one macro used by both types, so a
  setter added to one reaches the other.
- **The tree rows.** `Tree` and `SliverTree` both make their rows through one function,
  `row`.

The gesture itself is unchanged. The shell has carried the reordering drag since milestone
252 for any widget that answers `reorder_index`, and the rows of a sliver answer it as the
box list's rows do.

## Rows built on demand are found again

The shell finds the widget under a gesture by its identity. It looked only in the tree it
holds. A row a list builds while laying out, as a sliver list does, is not in that tree.
It is in what the frame built, which `Ui::built_widget` searches (milestone 858).
`frame_widget` already looks in both places. The click path used it, but the reorder path
did not. So a row of a sliver list was lifted, carried and scrolled with, then dropped
with no message: the drop looked for the row in the tree alone.

Every reorder lookup now goes through `frame_widget`: the drop, the drop target, the
source row behind a grip, the insertion line and the slot motion. The same change
reaches a `Draggable` that needs a long press inside a lazily built row.

Finding the row is not enough once the carry scrolls the view. A row carried past the bottom
of the window takes its own place out of the window, so the list stops building it and
the drop finds nothing again. The box list never had this problem, because all of its rows
exist. The shell now tells the runtime which row it carries, and the index it was lifted
from, on every frame of the drag (`Runtime::set_carried_row`). A sliver list that builds its
rows on demand builds that one too, even out of view. It keeps the row without placing it,
so nothing of it is drawn or hit. That costs one extra build per frame while a row is
carried, and nothing otherwise.

A list of given children (`SliverList::children`) is a different case. Its widgets live in
the tree the application returned, but under a sliver, which no tree walk enters. That is
why both new slivers build their rows on demand rather than handing over a list. The tree
needs this too: its chevron is told apart from the rest of the row by a positional tap,
and that tap looks the row up by identity.

## Tests

- **`frus-widgets`:**
  - A sliver reorderable list of a thousand rows builds only what is near the viewport.
  - Its row bodies are drop targets, and its grips are drag sources.
  - A drop past a row settles one earlier, and a drop onto itself does nothing.
  - A sliver tree's rows can be found once built. The chevron toggles, and the body
    selects.
- **`frus-shell`, driving the window:**
  - A row of a `SliverReorderableList` is held, carried over the lower half of the fourth
    row and released. The application receives `Row(0, 3)`.
  - A row carried past the bottom of the window scrolls the view, and lands near the end.
