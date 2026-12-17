# Milestone 925 — Flow

Part of the stability audit's T-55 residuals, after `ListView::separated` (890),
`TweenAnimationBuilder` (893) and form autovalidation (894). `TwoDimensionalScrollView` remains.

## Objective

`Flow`, matching the reference's: children laid out once, then painted where a function says —
moved, scaled, turned and faded — so that a movement that changes every frame (a fan of buttons
opening out of a corner, cards spreading, a menu unfolding) costs a paint and no layout.

- The function is handed the flow's size and each child's (`FlowContext`) and paints the children
  it wants with `paint_child(i, FlowTransform)`. A child never painted is not shown and takes no
  presses.
- A `FlowTransform` is an offset from the flow's top left, a scale and a turn about a pivot (the
  child's top left by default, as the reference's matrix is about its origin), and an opacity.
- A child is laid out at most the flow's size unless `child_constraints` says otherwise.
- The flow's size does not depend on its children: the room, or `width` and `height`. What is
  painted past its edges is cut off unless `clip(false)`, as the reference clips by default.

## Design

`CustomMultiChildLayout` (milestone 601) already runs its function during the paint walk, every
frame, with the box known, and walks the children straight after. A flow is one: its function
lays every child out under its constraints, hands the sizes to the application's paint function,
places each painted child at its offset, and takes back (`forget_child`) the ones not painted. The
scale, the turn and the opacity are not the layout's to say. Each child is wrapped in a private
`FlowChild` that reads its frame's `FlowTransform` from a cell the function fills, and answers the
existing `transform_scale`, `transform_rotate` and `opacity_group` hooks from it. Rendering and
hit-testing then follow the same paths as a `Transform` and an `Opacity`.

## Left out

- **Paint order.** The reference paints children in the order the function paints them; here they
  stack in the order they were given, whatever the function's order. To bring one to the top,
  give it last. Reordering would need the walk to take its children in an order a widget states,
  which nothing else needs yet.
- A full 4×4 matrix: the transform is an offset, one scale and one turn, which is what the
  framework's layers carry. Per-axis scaling and perspective are not offered.
- The reference's `shouldRepaint` and `shouldRelayout`: the function runs every frame the flow is
  walked, which is what a flow is for, and costs only the function.

## Tests

- Unit (`flow.rs`): the function handed the flow's and the children's sizes, the children painted
  and pressed where it said; a child never painted neither shown nor pressed; a child scaled about
  its top left (the layer's matrix doubles and keeps the corner), turned and faded; what is painted
  past the edge cut, and not with `clip(false)`; children laid out under the constraints asked.
- Shell (`flow_tests`): the child painted where the application's state puts it, and pressed there
  after it moved.
