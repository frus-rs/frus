# Milestone 1053: a stack of pinned layers in a page that scrolls

A `Stack` is as big as its largest unpinned layer, and with none it takes the room it is given. Down a page
that scrolls there is no room to take: a stack whose layers are all `Positioned` had no height, and
nothing of it was seen.

## What changed

- On an axis with no end, such a stack is **what its pinned layers need**: the largest of each layer's own
  size with its distances from the edges.
- A layer pinned to two opposite edges is there as large as it is alone; it fills the space between them
  once the stack has its size.
- The page is laid out again when the pins change, or what is in such a layer.

## Decisions

- **The reference refuses this case**, with an error that asks for a size. A blank is worse than an error
  and a height is better than both.
- **Only there.** A stack that is given a room still takes it, and one with an unpinned layer is still
  that layer's size, however far a badge hangs out of it.

## How it was checked

`crates/frus-widgets/tests/lone_page.rs`: layers from the top, from the bottom, from both edges, and of a
height of their own, in a scrolled column; pins that change; an empty stack; one with an unpinned layer.
The suite of `frus-widgets` and the reference pictures.

## Not done

- `AnimatedPositioned` layers in such a stack move the rest of the page, which is laid out again at every
  step of the move. Give the stack its size to avoid it.
