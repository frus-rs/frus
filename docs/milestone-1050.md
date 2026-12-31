# Milestone 1050: a video beside others in a line

Milestone 1048 left two cases. A `Texture` under a header in a column, without `Expanded`, was as tall
as the column and ran past its end. A `Stack` with only a video in it, under its controls, had no
height.

## What changed

- A widget whose default size is **the whole of its parent** has no size but the room's. Along a line
  it shares, it now takes what the others leave. Two of them share it.
- What holds one, and has no size of its own, is in the same case: a padding, a nested column, a row.
  The request goes up through lines, where a plain request to fill stops.
- A `Stack` passes on that request from its layers. One whose layers are all pinned makes it itself.
- A `Stack` is part of the layout's fingerprint with its layers. It was hashed by its style alone, so
  a page laid out again with a taller layer kept the box of the frame before.

## Decisions

- **No new method on widgets.** The case is read from what they say already: a soft size
  (`soft_extent`) of 100 %. A default in pixels, a list's or a field's, still stands along a shared
  line.
- **The reference stops with an error there.** It leaves the line unbounded, and a texture has no size
  to answer with. What is left of the line is the only useful answer, and what `Expanded` would give.
- **Nothing is taken where the line has no end**, in a scrolled column: the video has no height there,
  and its neighbours do not move. Give it a height or an `AspectRatio`.
- **Growing starts from the content**, so a nested line keeps the size of its other children when
  there is no room to take.

## How it was checked

`crates/frus-widgets/tests/lone_page.rs`: beside others in columns and rows, inside what holds it, in a
scrolled column, in stacks of the three fits.

## Not done

An `AspectRatio` beside others in a **row** still asks for the whole width.
