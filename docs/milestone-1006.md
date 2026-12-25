# Milestone 1006: a layout table

Issue #603 asks for the reference's layout `Table`: widgets in rows and columns, with
flexible or intrinsic columns and a vertical alignment per cell. frus's `Table` is a data
table, with headers, sorting and selection. The layout one is `TableLayout`.

## The API

- **`TableLayout::new()`**, with:
  - `row(TableRow)`;
  - `column_width(index, TableColumnWidth)` and `default_column_width(..)`. The default
    is `Flex(1.0)`, as in the reference;
  - `default_vertical_alignment(..)`;
  - `row_gap(..)` and `column_gap(..)`.
- **`TableRow::new().cell(widget)`** adds a cell: any widget, or a `TableCell`.
- **`TableCell::new(child).vertical_alignment(..)`** says where a cell sits in its row.
- **`TableColumnWidth`** is one of four widths:
  - `Fixed(px)`;
  - `Flex(factor)`, a share of what the other columns leave;
  - `Fraction(f)`, a share of the table's width;
  - `Intrinsic`, as wide as the widest cell.
- **`TableCellVerticalAlignment`** is one of four places:
  - `Top`, the default;
  - `Middle`;
  - `Bottom`;
  - `Fill`, stretched to the row's height.

## How it is laid out

The table is a grid in the layout engine. frus-layout's `Style` learns
`grid_tracks: Option<GridTracks>`, one `Track` per column:

| Column width | Track | Grid track |
| --- | --- | --- |
| `Fixed(px)` | `Length(px)` | `length(px)` |
| `Fraction(f)` | `Percent(f)` | `percent(f)` |
| `Flex(f)` | `Flex(f)` | `minmax(0, f fr)` |
| `Intrinsic` | `MaxContent` | `max-content` |

A flexible column is `minmax(0, fr)` rather than a bare `fr`. A bare one never goes below
its content, and the reference's flexible column gives way down to nothing.

The rows are `auto`, so a row is as tall as its tallest cell. A cell's vertical alignment
is its `align_self`, and the table's default alignment is the grid's `align_items`.
`TableCell` changes only that: it is a transparent wrapper, and an inner cell's answer
wins over an outer one's.

`Style` is a plain value that is copied and hashed. So `GridTracks` is a handle on an
interned list: two equal lists give one handle, and each distinct list is stored once.
`Style::is_grid()` now answers for both kinds of grid where the widget layer asked about
`grid_columns`.

Cells go to the grid in order, so every row must have as many cells as the widest row. A
short row is filled out with empty cells. A wider row added later fills out the rows
before it.

## Alternatives weighed

- **A custom multi-child layout.** `CustomMultiChildLayout` measures its children, but
  its own size is the room it is given. A table is as tall as its rows, so its size must
  come from its children.
- **Nested rows and columns.** A column of rows cannot give every row the same column
  widths when a column is intrinsic: that needs the widest cell of the whole column.

## Not covered

- **The baseline and intrinsic-height alignments.** Baseline alignment is resolved by the
  widget layer for flex rows only.
- **Borders and row decorations.** The widget layer does not see the table's row and
  column edges at paint time. A cell can carry its own decoration, and the gaps space the
  cells.
- **`MinColumnWidth` and `MaxColumnWidth`**, which the grid has no track for.
- **Right-to-left reading.** The columns run from the left whatever the reading
  direction.

## Tests

`tablelayout::tests`:

- the fixed, intrinsic and flexible columns are each sized their own way;
- a fraction is a fraction of the table's width;
- each cell sits in its row where it says, and a cell that says nothing follows the
  default;
- short rows are filled out wherever the widest row comes, and the gaps space the cells.
