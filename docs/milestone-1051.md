# Milestone 1051: proportions where the room does not decide

What milestone 1050 left: a video in a column that scrolls had no height, and an `AspectRatio` beside
others in a row took the whole width.

## What changed

- A `Texture` is **measured**: where nothing bounds its height, it is as high as its frame is wide. So
  are `VideoPlayer` and `CameraPreview`. Before the first frame the ratio is 16:9, that of most films,
  so that a page does not start with a hole.
- An `AspectRatio` in a shared row takes the width the others leave and derives its height from it. It
  is held to the height of the row, as in the reference, and gets narrower for it.
- `VideoPlayer` is the same box before its film is open as after.

## Decisions

- **A share is a basis of 0 %, not 0 px.** Where the line has a length, everyone starts from nothing and
  the room is shared out. Where it has none, a percentage of it is unknown and the content counts,
  which is then the picture's height.
- **The height of a ratio is derived in `frus-layout`.** taffy derives one side from the other when the
  style gives it, not when a row decided it.
- **A page that holds a texture takes its fingerprint again every frame**: the ratio is read from the
  frame, which no configuration says.

## How it was checked

`crates/frus-widgets/tests/lone_page.rs`: in a scrolled column, alone, padded, under a stack and of a given
width; the first frame and one of another shape on the same page; a ratio in rows free, 60 high, shared by
two, in a column, in a card and in a page that scrolls.

## Not done

- A `Stack` whose layers are all pinned has no height in a page that scrolls: none of them says one.
- A page that opens a film of another shape than 16:9 moves once, when the first frame comes. Give it
  the height, or an `AspectRatio`, when the shape is known.
