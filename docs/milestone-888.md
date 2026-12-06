# Milestone 888 — A shrink-wrapped scroll view measures its content as it is drawn

A device run of the `dio` example surfaced a layout bug (audit T-01/T-02): after a request was
cancelled, the page's detail line — a bare, wrapping `Text` added below a short title in a
`SingleChildScrollView` — never appeared. The short title painted; the paragraph below it did
not, and no amount of scrolling brought it back. On the home screen a list card's subtitle was
clipped off at the same spot. A desktop reproduction (a scroll view whose content is shorter
than the room, grown by a wrapping child) showed the same: the content clip ended above the
paragraph.

## The cause

A `SingleChildScrollView` does not fill its scroll axis; it sizes that axis to its content, up
to the room on offer (milestone 590) — so a view whose content is shorter than the room is as
tall as its content, exactly like a `Scaffold` body. That size comes from a measure that lays
the content out in a tree of its own (`ui.rs`, the `scroll_content` branch of
`build_layout_scoped`).

The measure left the **cross** axis free (`hug_x` / `hug_y`), even when the parent had
**stretched** it to a definite width. So a paragraph was measured at its natural, *unwrapped*
width — one line tall — while the paint, which lays the content out at the viewport's real
(stretched) width, wrapped it onto several. The viewport was sized to the one-line height, and
every line of the paragraph below the first, along with any sibling the column placed after it,
fell outside the content clip (`clip.intersect(viewport)`) and was never drawn. Because the view
believed its content ended at that short height, there was nothing to scroll to.

On the device the detail's four wrapped lines sat at `y = 767` under a clip that ended at
`y = 754`; `runs = 4` in the renderer confirmed the glyphs were shaped and then clipped away.

## The fix

The measure now lays the content out the same way the paint does: free on an axis that scrolls,
and **held to the offered number on an axis that does not**. A hugging cross axis is offered as
max-content (`None`) and stays free — its natural size, so a horizontal strip of fixed-height
chips still hugs to its content height (issue #65), because a bound *caps* a dimension, it does
not stretch it. A cross axis the parent has stretched arrives as a real number, and the content
is held to it, so a wrapping paragraph measures its wrapped height and the viewport grows to
hold all of it.

```rust
// before: the cross axis was forced free even when the parent fixed it
hug_x || axis.free_x() || w.is_none(),
hug_y || axis.free_y() || h.is_none(),
// after: free only where the axis scrolls or is content-sized (offered None)
axis.free_x() || w.is_none(),
axis.free_y() || h.is_none(),
```

### The scroll view's own padding

A second device check (2026-12-06) still cut off the last line of a paragraph on a dio page.
The cause was the viewport's own padding. The content is drawn inside it, but it was measured
against the whole offered width. A paragraph that wraps onto six lines in what the padding
leaves fits on five at the full width, so the viewport came out one line short. The measure now
subtracts the padding from the offered box before laying the content out. The clamped answer
still compares with the box that was offered, because the padding is part of the viewport.

## Testing

- `crates/frus-widgets/tests/long_text_start.rs` grows a scroll view (as a `Column` child, so it
  shrink-wraps) by a long wrapping `Text` across two frames through one `Runtime`, and asserts the
  view keeps nothing to scroll (`max_y == 0` in a room far taller than the content) and that the
  content clip contains the paragraph's wrapped height. The test fails on the pre-fix measure
  (`max_y = 57`, clip a line short) and passes after.
- The same file holds a scroll view with 100 px of horizontal padding around a paragraph. It
  fails if the measure ignores the padding, and passes with the fix.
- The 2696 `frus-widgets` unit tests stay green, the horizontal-strip hug among them.
- Verified on the Huawei device: the cancelled-request detail line and the list card subtitle now
  paint in full, and the `dio` example drops the `Card` it had wrapped the result in to work
  around this.
