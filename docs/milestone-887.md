# Milestone 887 — A touch tooltip waits for a hold, not a tap

An icon-only control has no visible words, so it carries its label as a tooltip — the reference's
own answer, and ours: `BackButton`, `CloseButton`, `DrawerButton`, `EndDrawerButton` each wrap
their `IconButton` in a `Tooltip`, and anything may be wrapped in one by hand. A tooltip shows
"while the anchor is hovered" (`portal.rs`, `ui.rs`). On a touch screen there is no hover in the
mouse sense, so the shell makes a finger hover its target **while it is pressed down** — the
press highlight needs it (`hover.rs`, milestone 505). The side effect was that the tooltip
appeared on every press: an application's back arrow said "Back" on a normal tap, which it should
not. The reference shows an icon button's tooltip on a **long press**, not on a tap.

## Objective

On a touch screen, a tooltip appears only once the finger has rested on its target past the
long-press delay, as the reference does — a tap shows none. A mouse is unchanged (it shows the
tooltip the moment it hovers), and the press highlight is unchanged (it shows at once, since it,
unlike the tooltip, is what a press is meant to show). The screen reader reads the label in every
case, since that comes from the widget's semantics, not from the tooltip.

## Design

The press highlight and the tooltip both read `InputState::hovered`, which a touch press sets at
once. They cannot share a gate, so the tooltip gets its own signal: `InputState::touch_dwell_elapsed`,
set by the shell only once a finger has rested long enough. The overlay walk shows a
`Placement::Tooltip` when the anchor is hovered **and** either the pointer is a mouse
(`!pointer_touch`) or the dwell has elapsed (`ui.rs`). A mouse therefore behaves as before.

The shell runs a small clock, separate from the long-press recogniser (which arms only for
widgets that asked for a long press, and whose `Fired` state would swallow the release — a back
button's tap must still navigate):

- a touch press starts `tooltip_dwell_deadline` at `now + LONG_PRESS_DELAY` and clears
  `touch_dwell_elapsed`;
- `idle_control_flow` folds the deadline into the loop's `WaitUntil`, so the loop wakes for it;
- when it passes while a finger is still down on something and not dragging, `poll_tooltip_dwell`
  turns `touch_dwell_elapsed` on and asks for a frame (a bare wake is dropped on Android without
  a redraw request — milestone: winit android);
- a release or a cancel clears both, so the tooltip goes away with the finger.

A tap lifts before the deadline, so it never earns a tooltip. A drag (a scroll) sets `win.drag`,
which the fire guards against, so a tooltip does not appear mid-scroll.

## Verified

On the device (Huawei STK-L21), on the `dio` example's Echo page, whose app bar has a
`BackButton`:

- a finger held on the back arrow for under the delay shows the pressed highlight and **no**
  tooltip;
- held past the delay, the "Back" tooltip appears;
- lifting clears it.

A unit test (`tooltip::tests::a_touch_tooltip_waits_for_the_hold`) drives the three input states
directly: a mouse shows the tooltip, a finger not yet rested shows nothing, a finger rested shows
it.
