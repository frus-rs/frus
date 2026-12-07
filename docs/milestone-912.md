# Milestone 912: NestedScrollView

Stability audit item T-53. The framework had no way to put collapsing headers over a body
that scrolls on its own: a profile page whose banner folds away while its tabs of posts
scroll. A `CustomScrollView` with a `SliverAppBar` covers one list, but not a body of tabs
that each keep their own offset.

## What it is

```rust
NestedScrollView::new()
    .header(SliverAppBar::new().pinned(true).expanded_height(220.0))
    .body(TabBar::new(tab, Msg::Tab).tab("Posts", posts).tab("Likes", likes))
```

- `header(..)` / `headers(..)` take any slivers, drawn in order above the body.
- `body(..)` takes any widget.
- The body is given the viewport less what the pinned headers keep of it once collapsed. The
  view therefore scrolls exactly as far as its headers collapse.
- Other builders forward to the view: `physics`, `width`, `height`, `flex`, `on_scroll` (how far
  the headers have collapsed), `restoration_id`, `keyboard_dismiss_behavior`.
- It draws no scrollbar of its own: the bar belongs to the list in the body.

## How the gesture is shared

- **The body piece.** A new sliver kind, `SliverKind::Body`, laid out under a *tight* box. A
  list in it that has a default size (a `ListView`'s 200) does not keep it. Its extent is the
  viewport less the summed minimum extents of the pinned headers (`Pinned` and
  `FloatingPinned`, through `SliverPadding` too).
- **Which areas belong to it.** The walk records the view as `Scrollable::nested` for every
  scroll area inside the body, the way a pull-to-refresh host is recorded (`nest_host` in the
  builder, saved and restored around the body). `Ui::nested_outer(id)` answers the view's area
  for a vertical, non-reversed inner area.
- **The rule**, `split_nested_scroll(delta, inner, outer, outer_max)`:
  - pushing on, the headers collapse first and the rest goes to the list;
  - pulling back, the list comes home first, then the headers come out;
  - what neither takes goes to the list, whose physics refuses it at its edge (glow, bounce);
  - the two shares always add up to the movement.
- **The finger.** In the shell's scroll drag, next to the sheet split (milestone 515). A press
  on the list also stops a fling still running on the headers.
- **The wheel.** The same split, on the scroll targets.
- **The fling.** In the runtime:
  - `share_nested_flings` runs each frame after the ballistic step. A list flung on hands the
    view what it travelled while the headers could still collapse, by moving offset between the
    two and correcting the fling's `shift`, so the content keeps its place on screen.
  - A bounce past the list's start is handed back the same way.
  - With clamping physics, a list flung back that hits its start gives the remaining velocity to
    the view as a fling of its own, rather than glowing at an edge with a header behind it.

## Tests

- `frus-widgets` `nestedscroll.rs`:
  - the split rule: on, back, and that the shares add up;
  - the body is the viewport less the pinned header, and its list names the view;
  - a header that scrolls away leaves the whole viewport;
  - the body stays last whatever order the builders are called in;
  - an unsized view fills its parent, as a custom scroll view does;
  - a fling on collapses the headers then scrolls the list;
  - a fling back brings the list home, then the headers out.
- `frus-shell` `nested_scroll_tests`, through the driver's real events:
  - a finger drag collapses the headers first, then scrolls the list, and coming back moves the
    list first;
  - a fling collapses the headers and carries the list on;
  - the wheel collapses the headers first and comes back through the list.

## Not done

- **Horizontal nested views**: the coordination is vertical only.
- **The reference's `floatHeaderSlivers`**: a floating header coming back before the list has
  returned to its start.
- **Overlap absorbers**: the reference's `SliverOverlapAbsorber`/`Injector` pair. A pinned
  header here takes its room out of the body, so nothing is drawn under it.
- **Unsized at a bare layout root**: an unsized custom scroll view at a bare layout root keeps
  its 200-pixel default. Inside a parent (a page body, a column) it fills the room. This is
  existing behaviour of every scroll view, not specific to this one.
- **No device check yet.**
