# Milestone 893 — TweenAnimationBuilder, the generic implicit animation

The named implicit animations (`AnimatedOpacity`, `AnimatedScale`, `AnimatedPadding`, …) each
animate one property of a widget. There was no way to animate an **arbitrary value** and rebuild
a child from it — a count ticking up, a custom colour blend, a gauge's needle — without writing a
bespoke widget. The stability audit listed it among the T-55 residuals (the reference's
`TweenAnimationBuilder`).

## Design

`TweenAnimationBuilder::new(begin, end, duration, curve, build)` animates any [`Lerp`] value from
`begin` to `end` and calls `build(value)` every frame with the interpolated value. It works for any
`T: Lerp` — `f32`, `Color`, anything that interpolates — so the common "animate this number and draw
from it" needs no new widget.

It is a **function component** over the frame-clock animation controller
(`use_animation_controller`), not the paint-time implicit engine the `Animated*` widgets use: those
deliver their value at paint, but a builder has to produce the child at **build** time, which is
where `AnimationHandle::value()` can be read. A unit controller carries the eased progress `0 → 1`;
the value is `begin.lerp(end, progress)`.

The component keeps three things across frames, by its identity: the controller, the tween's current
`begin`, and the last `end` it saw. The rules:

- **Mount.** If `begin == end` it sits still at `end` (a value that appears already settled does not
  play an entrance — the same rule the named implicit animations follow). Otherwise it runs
  `begin → end` once.
- **A change of `end`.** It rebases: it reads the value shown right now
  (`begin.lerp(seen_end, progress)`), makes that the new `begin`, and runs to the new `end`. So a
  target that moves mid-flight is **continuous** — it carries on from where it is rather than
  jumping back to the original `begin`.

## Testing

Two tests drive the component through the frame clock (`tick_animations`) and read the number it
drew: one checks it mounts at `begin`, is halfway at the half-time (linear), and arrives at `end`;
the other heads to 100, gets halfway (~50), then has the target dropped to 0 and checks the next
frame stays near 50 (continuous, no jump) before travelling down to 0.

The other T-55 residuals (`Flow`, Form autovalidate-on-interaction, `TwoDimensionalScrollView`)
remain for later milestones.
