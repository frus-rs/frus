# Milestone 858 — Every virtualised list answers the keyboard

L-048, the rest of milestone 855. That milestone moved `FileTree` onto a virtualised list and
gave its rows two hooks the frame keeps (`Widget::on_row_key`, `Widget::on_modified_click`),
because a row the list built for one frame was gone by the time the shell asked it about a key.
It left every other list as it was, and the tree without a double click, Page Up and Page Down,
`*`, drag and drop, the keys of a focused row the wheel had taken out of view, and Android's
word that the tree is multiselectable.

## What was wrong

A probe through the shell (`list_keys_tests.rs`, written first and run on the code as it was)
puts a thousand rows in a `ListView::builder`. All four of its tests failed:

- **A button in a row did not answer Enter.** Tab reached it; Enter did nothing. This is the
  root cause, and it is wider than keys. The shell answers Enter, Space, Left, Right, Home and
  End by finding the focused widget with `find_widget` over the retained tree, and asks the same
  lookup for a double click, a secondary click, a long press's position, a drop, an
  announcement — 74 places. A list's rows are built during the walk, into an arena that was
  dropped with the walk, so none of them was ever found. Milestone 855 worked around it for one
  widget, with closures the frame keeps.
- **A tappable `ListTile` could not take the focus** (Tab found nothing in a list of tiles):
  it answered the pointer alone.
- **Down stopped at the last row built.** The shell's arrows search by geometry among the
  stops that exist, and a list builds only its window; there was no Page Up, Page Down, Home
  or End in a list.
- **A focused row scrolled away was not built**, so its keys went nowhere.

## What was done

### The frame keeps what it built (frus-widgets, frus-shell)

The arena the walk builds rows, pages and builders' content into is now owned by the `Ui` until
the next frame replaces it, with the identity and root of each subtree built (`Builder::keep`
records them; an arena never moves what it holds and nothing is added once the walk is over, so
the pointers stay good while the `Ui` lives). `Ui::built_widget(id)` finds any widget under
those roots. The shell's lookups by identity all go through `frame_widget`, which asks the
retained tree first and the frame's rows after it. Enter, Space, Left, Right, Home and End on a
row, a double or secondary click on one, a drop on one, now reach the widget that was drawn.

A repaint boundary holding a focus stop in a list's row is not replayed from the paint cache,
since a replay builds no row (the same rule milestone 855 gave `on_row_key`).

### A desktop list's keys (`ListView::keyboard_navigation`)

While the walk is inside a row of a virtualised list it knows which list, which row and which
of the row's focus stops it is at (`RowCtx`), and the `Ui` records each stop's place. A list
built with `.keyboard_navigation(true)` answers, for the stops of its rows that answer no keys
themselves, Up and Down (Left and Right in a list that runs across), Home, End, and Page Up and
Page Down by a window less one row (`Ui::list_page`), a reversed list's rows taken in screen
order. The target is the same stop of the other row — the second button of a row goes to the
second button of the next — so a row with several controls keeps its column. A row already
built takes the focus at once; one that is not becomes a `RowSlot` the shell keeps and gives the
focus to as soon as the frame that scrolled to it has built it (`Ui::list_stop`). The scroll is
`Ui::reveal_list_item`'s, at once. At an end the key is taken and nothing moves, so the arrows
do not wander out of the list. `RowKey::page` tells a row's own handler, such as the tree's, how
many rows its window holds.

Off by default: elsewhere the arrows keep moving the focus by where things are on the screen.
A tappable `ListTile` is a focus stop now. The virtualised `Table` turns it on for its rows'
check boxes.

### The focused row stays built

The `Ui` records the rows of lists the focused stop is in, with their keys, and the runtime
hands them to the next frame, which builds and walks such a row after the window when it is out
of it: off screen and clipped away, but a focus stop with its keys. A list that can say where a
key is now (`find_child_index`; the tree says it) follows the row when rows above it come or go.
The wheel takes the focused row away and Down still goes to the row after it, the list
scrolling back there.

### The tree

- **A double click activates**: `on_activate`, or without it a folder opens or closes. The
  shell counts the clicks on one target within the double-click time and slop
  (`ClickModifiers::count`), so the first click selects at once and the second opens. A
  double-tap handler would have held every single click back until the time ran out.
- **Page Up and Page Down** move by a window less a row, past a loading row; with Shift they
  select the range from the anchor.
- **`*`** opens every closed folder among the row's siblings, a lazy one too.
- **Drag and drop** (`on_move(id, folder)`): every row carries its node (the `drag_payload`
  hook) and is a drop zone. A folder's row takes a dragged row into itself, a file's row into
  that file's folder, and the tree around its rows to the root (`None`). A move into itself,
  into something inside itself, or where it already is, is refused, and a refused target is not
  highlighted. The row it would drop into is outlined and washed in `drop_color`
  (`FileTreeTheme`, `primary` by default, transparent for none). Near the tree's edges the shell's
  autoscroll for a carried item scrolls the tree, so a folder out of view (not built) is reached
  by bringing it into view: rows that are not built need no target of their own. A row lifts on
  the first movement with a mouse and on a hold on Android and iOS, so a finger still scrolls
  (`drag_on_long_press` overrides it).
- **Android** hears the tree as a hierarchical collection, multiselectable when it is:
  `CollectionInfo.obtain(rows, 1, hierarchical, selectionMode)` with `SELECTION_MODE_MULTIPLE`
  or `SINGLE`, its row count `-1` (unknown: most rows are not built). The bridge passes a third
  number per node, the collection's kind; a multiselectable list says so too.

## How it was tested

- **The probe, before and after** (`frus-shell`, `list_keys_tests.rs`, through the shell's own
  key and pointer handling): Tab reaches a button in a lazy list and Enter presses it; Tab
  reaches a tile and Enter and Space tap it; with `keyboard_navigation`, a click on row 1, Down
  past the window (the list scrolls to each row), End to row 999 and Enter on it, Page Up about a
  window back, Home, Page Down about a window on, Up at the top staying put; and the focused row
  wheeled out of view keeping the focus, Down going to the next row, scrolled back, and Enter on
  it. All four failed before the change and pass after.
- `file_tree_tests.rs`: a double click opens a file and two slow clicks do not; Page Down,
  Page Down, Page Up through rows not built and Shift+Page Down selecting the range; `*`
  opening all twenty folders with the focus kept on the row though it moved 1,500 rows down; a
  focused row wheeled away keeping its keys; a folder dragged onto another moved into it with
  the target highlighted on the way, and a folder dragged onto itself offered nothing; a file
  dragged to the bottom edge scrolling a tree of 520 rows until a folder that was not built
  comes into view, and dropped on it. The existing tests run with `on_move` on, so clicks and
  keys are checked on draggable rows.
- `filetree.rs`: Page Up and Page Down, `*`, single, double and Ctrl-double clicks; the move
  rules asked of the rows the frame kept (`Ui::built_widget`), as the shell asks them.
- `a11y_android.rs`: a multiselectable tree, a single-selection tree and a multiselectable
  list carry their collection kinds; the existing list test keeps its counts.
- `cargo clippy --target aarch64-linux-android --no-deps` for the bridge.

## Not done

- **A sliver list's rows** (`CustomScrollView`) are found by the shell now (Enter, double
  clicks), but get neither `keyboard_navigation` nor the focused row kept built: only
  `ListView` (and what is built on it — `FileTree`, the virtualised `Table`, `GridView`'s
  strips for the lookups) has them.
- **Page Up and Page Down** move by a window less a row from the focused row; a desktop list
  first goes to the last row fully in view and only then pages. Not done.
- `keyboard_navigation` takes no Shift range selection: a list does not know what its rows
  select. A row that wants it answers its keys itself (`on_row_key`), as the tree does.
- **Drag and drop**: no insertion between two rows (a drop goes into a folder, never "before
  this row"), no dragging several selected rows at once (the row dragged moves alone), no
  keyboard way to move a row, and the outline is on the row under the pointer — a file's row
  when the drop goes into the file's folder — not on the folder.
- **Android**: the tree's row count is said to be unknown (`-1`), which Android documents as
  undefined from API 34; what TalkBack says for it on older versions was not heard. Not run on
  a device: the mapping is checked as data and compiled for Android, and the Java side was read,
  not run.
- Not run in a browser or on a phone; everything above runs through the shell's driver.
