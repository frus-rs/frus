# Milestone 1048: widgets that take the room, under a parent with no size

A `CameraPreview` returned as an application's whole page, as the guide does, showed nothing.

## The cause

It asked for 100 % of its parent. `FrusApp` puts a portal around its pages, for the snack bars, and a
portal has no size of its own: 100 % of nothing is nothing. A column is the same. `FillAxes` says so
already, of fifteen widgets that had been written this way (milestone 404); these had not been moved.

## What changed

- `Texture` (so `VideoPlayer` once open), `CameraPreview`, `Sidebar` with a body, `Navigator::expand`,
  `DraggableScrollableSheet`, `OverflowBox`, `Carousel`, `WebViewWidget` and the native views ask for
  the room (`fill_axes`), on the axes where they were given no size.
- `AspectRatio` asks for the width. The layout dropped every request made by a box with a ratio: its
  own now goes up, its child's still does not.

## Decisions

- **The percentage stays, as a default** (`soft_extent`). Along a line shared with other children no
  request to fill is granted, and there these widgets keep the size they had. Some thirty
  arrangements were measured before and after: only sizes that were wrong changed.

## What it also showed

A large sliver app bar lays its title out in an `OverflowBox`. The reference picture of the open bar
said "Library…" where the title is "Library" and the bar mostly empty: the picture had kept the
defect. It is the only one that changed, and it now has the whole title.

## Not done

A `Texture` beside other children in a column, without `Expanded`, is still as tall as the column and
runs past its end. A `Stack` whose only layer is one still has no height, unless it is
`StackFit::Expand`.
