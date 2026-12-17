# Milestone 926 — A grid that scrolls both ways

The last of the stability audit's T-55 residuals, after `ListView::separated` (890),
`TweenAnimationBuilder` (893), form autovalidation (894) and `Flow` (925).

## Objective

A view that scrolls along both axes and builds only what is in view: a spreadsheet, a timetable, a
seat map, a large table. In the reference the core class is an abstract base that applications
complete with a delegate, and its usual concrete form is a table of rows and columns. frus gives
the concrete form directly as `TwoDimensionalScrollView`:

- `rows` × `columns` cells, cell `(row, column)` built by a function when it comes into view;
- each cell laid out at exactly its row's height and its column's width, one extent for all or
  one per index (48 and 96 points by default);
- a drag, a diagonal one included, the wheel and the keyboard moving it along both axes, with a
  scrollbar on each axis that scrolls;
- the room it is given, as a list takes it, unless it has a width and a height of its own.

## Design

A new widget hook, `virtual_grid`, describes the grid to the walk: the counts, the extents and the
factory. It sits beside `virtual_list` and is forwarded by every wrapper that forwards it
(`Box<dyn Widget>`, the transparent wrappers, `Responsive`), and named wherever the layout cache
and the relayout pass ask whether a widget windows its children.

The walk's branch for it follows the plain scroll view's: it works out the content's size from
the extents, registers one scroll area on both axes, and reads the offsets the runtime keeps. It
then turns the visible window into a range of rows and a range of columns and builds only those
cells. Each is built in a row scope of its own, as a list's rows are, laid out tight at its cell's
size, kept for the frame and walked at its place. The overscroll glow and the scrollbars follow
as for any scroll area.

The extents are worked out once per frame: arithmetic when they are uniform, a running sum when
they are given per index, so a per-index function is asked once per row and column each frame.

## Left out

- **Pinned rows and columns** (a header row and a first column that stay put), which the
  reference's table offers. Today they are an overlay of the application's.
- **Merged cells** spanning several rows or columns.
- **Locking a drag to one axis.** The reference's default turns a diagonal drag into a movement
  along the axis it started on; here a drag moves both axes freely, as the plain two-axis scroll
  view does.
- **Keep-alive, keys and restoration for cells.** A cell that leaves the view lets go of its
  state, and the offset is not kept across a restart.
- **Variable cell sizes measured from their content.** The extents are given, not measured.

## Tests

- Unit (`twodimensional.rs`): the line arithmetic (where each row starts, which are in a window)
  for uniform and per-index extents. In a 1000 × 1000 grid only the 25 cells filling the window
  are built and both axes scroll the whole grid. Scrolled both ways, it builds and places the cells
  at the offsets. Each cell takes its row's height and its column's width, and a grid smaller than
  its window does not scroll.
- Shell (`two_dimensional_scroll_tests`): a diagonal drag moves the grid down and across at once,
  the first cell leaving the view.
