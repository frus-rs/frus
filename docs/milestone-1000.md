# Milestone 1000: subtree switches, a chevron button and a corner ribbon

Issue #603 lists smaller widgets the reference has and frus did not. This milestone takes
four of them: two switches that act on a whole subtree, and two small widgets.

## The API

- **`TooltipVisibility::new(visible, child)`** shows or hides every tooltip below. A hidden
  tooltip shows neither on hover nor on a long press, and a pinned one stays hidden too.
- **`HeroMode::new(enabled, child)`** switches the shared elements below on or off. Off, a
  `Hero` takes no part in a route transition: it stays on its own screen, as two heroes
  that do not match do. A tab kept alive out of view is the usual case.
- **`ExpandIcon::new(expanded)`** is a chevron button that turns half a circle when what it
  controls opens. It has `on_pressed`, `size`, `padding`, `color`, `expanded_color` and
  `disabled_color`.
- **`Banner::new(message, location, child)`** draws a diagonal ribbon across a corner of
  `child`. `BannerLocation` chooses the corner: `TopStart`, `TopEnd`, `BottomStart` or
  `BottomEnd`. It has `color` and `text_style`.

`Banner` is not `MaterialBanner`. `MaterialBanner` is a message with actions across the
top of a screen; this one is the reference's corner ribbon.

## The switches go down the render walk

The reference's two switches are inherited widgets, which the widget below reads while it
builds. A frus `Tooltip` or `Hero` is built before it knows where it sits, so the
switches cannot be read at build time. Instead, the render walk carries a small value
down, `SubtreeModes { tooltips, heroes }`, starting from everything on. A new widget hook,
`subtree_modes(inherited)`, lets a widget change that value for its subtree. The walk
applies it before the widget and its subtree, and puts the old value back after.

- **Tooltips:** a tooltip's bubble is an overlay. The walk shows it only while
  `modes.tooltips` is on.
- **Heroes:** a hero is recorded for the flight only while `modes.heroes` is on.
- **Repaint boundaries:** the value is part of the context a repaint boundary is cached
  under. A cached subtree painted with tooltips on is not reused once they are off.

**The wrappers stay transparent.** Both switches are transparent wrappers: the child is
laid out, drawn and hit as if they were not there. The forwarding macro relays the new
hook to the child by default, in every variant, so the existing wrappers needed no
change. A new variant, `modes`, is for the two wrappers that answer the hook themselves.
`Box<dyn Widget>` and `Responsive` forward the hook as well. The guard tests that check
every hook is forwarded cover it.

A nearer switch wins. `TooltipVisibility(false, TooltipVisibility(true, tip))` shows the
tip.

## ExpandIcon

It follows the reference's `ExpandIcon`:

- **Size:** a 24-point `expand_more` glyph in 8 points of padding. The tap target is never
  under 48 points square, the reference's minimum for an `IconButton`, with the glyph
  centred in it.
- **Motion:** it turns through 180° over 200 ms on the fast-out-slow-in curve. It starts
  already turned when it starts open.
- **Colour:** translucent black on a light theme and translucent white on a dark one. It
  is fainter when disabled.
- **Press:** `on_pressed` is told whether the control **was** expanded, so the
  application flips the state.

The chevron turns through `AnimatedRotation`, and the tap is an `InkWell`. The button
says "Expand" or "Collapse" to a screen reader, with its expanded state.

## Banner

It follows the reference's painter:

- **The band:** 12 points tall, turned by 45°, its lower edge crossing the corner 40
  points in.
- **Bottom corners:** the band is moved in so that it reads the same way up.
- **Colour and shadow:** a translucent red band with a black shadow blurred by 6 points.
- **Text:** white type at 85 % of the band's height.

The band, its shadow and its text are drawn flat around the pin, then turned about it in
one transformed layer, drawn over the child (`paint_over`). It takes no room and no taps.
Start and end follow the reading direction, as in the reference's table.

## Tests

- A tooltip under `TooltipVisibility(false)` is not shown to a resting mouse. Under `true`
  it is shown, and a nearer switch wins.
- Under `HeroMode(false)`, a matched pair of heroes mid-transition draws two boxes, one on
  each screen, instead of one flying box.
- `ExpandIcon`:
  - It is a 48-point button.
  - It is described as "Collapse" when open.
  - A press sends the state it was in.
  - It is turned half a circle about its middle when open, and not at all when shut.
  - It is fainter without a handler.
- `Banner`:
  - Each corner is pinned and turned as in the reference's table, in both reading
    directions.
  - The ribbon is one turned layer holding the message.
