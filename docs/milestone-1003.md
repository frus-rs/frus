# Milestone 1003: tap region groups and a drag boundary

Issue #603 lists smaller widgets the reference has and frus did not. This milestone takes
two of them: regions that hear a press inside or outside them without holding the focus,
and a region a draggable cannot be carried out of.

## The API

- **`TapRegion::new(child)`** hears every press. It has `on_tap_outside`, `on_tap_inside`,
  `group` and `enabled`.
- **`TapGroup`** names the regions that act as one: `TapGroup::named("menu")`,
  `TapGroup::new(7)`, or `TapGroup::TEXT_FIELD` for the focused field's group.
- **`DragBoundary::new(child)`** keeps every `Draggable` inside `child` within its box.
- Under them: `Widget::tap_region_spec`, `Widget::on_tap_inside` and
  `Widget::drag_boundary`; `Ui::tap_regions` and `Ui::tap_region_split`; a new `boundary`
  field on `DragSource`; and `nearest_within_boundary`, the clamp itself.

## TapRegion

Before, `on_tap_outside` belonged to fields and was heard only while the field held the
focus. A menu that closes on a press elsewhere, or a panel and the button that opened it,
had no way to know.

- **When.** The message is sent when the finger or the button goes down, before the focus
  moves and before anything under the pointer reacts, as the reference's surface does on
  the pointer-down event. Insides are sent first, then outsides, each in paint order.
- **Groups.** A press is inside a region when it lands in the region's own box, or in the
  box of any region of the same group. A menu and its button in one group both hear "inside"
  on a press on either, and both hear "outside" on a press elsewhere.
- **Nesting.** A region inside another is inside both: a press in the inner box is in the
  outer one too.
- **Overlays.** Regions behind an open modal or menu are not reached through it, the same
  rule every other pointer registry follows (milestone 861). A press on a dialog is outside
  the page's regions.
- **Disabled.** A disabled region is not recorded at all: it hears nothing, and a press on
  it is not inside its group.
- **The text field's group.** A region in `TapGroup::TEXT_FIELD` belongs to the focused
  widget: a press there is not a tap outside it. The field keeps the focus and its keyboard,
  and does not hear its own `on_tap_outside`. This is how a formatting toolbar beside a
  field works. It extends the tap region that a field's own box already was (milestone 959).

**Not covered: `consumeOutsideTaps`.** The reference can make a press outside a region go
nowhere else. That needs a way to withdraw a press from every other registry, which the
shell does not have yet. An application that needs it can put a barrier over the page.

## DragBoundary

The reference has `DragBoundary`, which its reorderable list uses to keep a dragged row in
the list. Here it applies to every `Draggable`.

- **Recorded at the frame.** The walk scopes the nearest enclosing boundary the same way it
  scopes a field's tap region. Each drag source records the boundary's visible box, so a
  boundary that is partly scrolled away stops the copy at the part on screen.
- **The clamp.** The carried copy is moved the least distance that puts it wholly inside the
  boundary. On an axis where it is larger than the boundary, it keeps to the boundary's top
  or left edge. This is the reference's `nearestPositionWithinBoundary` for rectangles.
- **The drop follows the copy.** The point a drop target is looked for is where the finger
  would be on the copy as it is held, not where the finger has wandered off to. A target past
  the boundary's edge is not highlighted, and is not offered the drop.
- **Auto-scroll follows the copy too.** The scroll near a viewport's edge reads the carried
  box, which is the clamped one.

## Tests

- `tapregion.rs`: the clamp inside, past an edge and larger than the boundary; group names;
  a nested region; a disabled region left out of the frame.
- `app.rs` `tap_region_tests`: a press inside a group and outside the rest, a press in a
  lone region, a press nowhere; a region of the text field's group keeping the field
  focused; a draggable stopped at its boundary's corner with the target below out of reach.
