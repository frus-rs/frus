# Milestone 911: tooltip timing

Stability audit item T-52. Until now a `Tooltip` showed while its child was hovered and left the
moment it was not. Since J887 a finger also had to rest past the long-press delay first. It had
no clock, so none of the reference's timing parameters could be expressed.

## What a tooltip does now

| | Mouse | Finger |
|---|---|---|
| Shows | after resting `wait_duration` on the child (0 s) | on a long press (`LongPress`, the default), or on a tap (`Tap`) |
| Hides | `exit_duration` after leaving the child (0.1 s) | `show_duration` after the finger lifts (1.5 s), or at once on a touch anywhere else |

- `TooltipTriggerMode::Manual`: nothing a finger does brings the bubble up. `Tooltip::open(bool)`
  decides alone, whatever the pointer does. As in the reference, the trigger mode is about touch
  only, so a mouse still shows a manual tooltip by resting on it.
- `TooltipTheme` has the four matching fields (`wait_duration`, `show_duration`,
  `exit_duration`, `trigger_mode`). The defaults are the reference's
  (`TOOLTIP_WAIT_DURATION`, `TOOLTIP_SHOW_DURATION`, `TOOLTIP_EXIT_DURATION`).
- Durations are in seconds, as the hover card's are.

## How

- `Widget::tooltip_timing()` hands the walk a `TooltipTiming`. It is forwarded through `Box`, the
  transparent wrappers and `Responsive`. Every `Placement::Tooltip` overlay goes through it, so a
  `RichTooltip` gets the same timing with the default numbers.
- `Runtime::tooltips` keeps one `TipIntent` per tooltip: whether the child was under the pointer
  and since when, whether the bubble shows, and until when once a finger has lifted.
  `tooltip::step_tip` is the pure state machine; the walk moves it to the frame's time and asks
  for another frame while a delay runs.
- A finger lift is seen as "the pointer is gone while the last pointer was a finger". A tap
  counts only if the finger was still on the child when it lifted: a finger that slid off it,
  as when scrolling, shows nothing.
- **A child that is no press target.** The bubble used to show only when its child was the
  hovered press target, so a tooltip round a bare icon or label never showed, which is exactly
  the case the tap mode is for. The pointer now counts as on the child also when it is inside
  the child's visible box and no press target is hovered at all. A press target that is hovered
  there (a dialog's scrim, a button drawn over the spot) is in front, so the bubble stays away.
  The tooltip declares a hover region with no cursor of its own, and the shell now draws a frame
  whenever the set of entered regions changes, so a mouse coming onto such a child is seen.
  The touch hold (J887) likewise no longer asks for a hovered target: it asks for a finger still
  down and not dragging, and a press inside a scroll view, which holds its list before it moves,
  counts as not dragging. Before this a hold inside a list never earned a tooltip.
- **Caching.** Nothing to do: a widget with an overlay is never part of a kept subtree
  (`plain_node`), so the walk passes every tooltip every frame and its clock is always stepped.
  Idle records are dropped at the end of the frame, since they hold nothing a fresh record
  does not.
- The test driver's `frame` now moves the runtime's animation clock (`runtime.time`) as the
  window's frame does. Before this, time stood still under the driver.

## Tests

- `frus-widgets` `tooltip.rs`, the state machine:
  - a mouse waits, shows, then lingers;
  - a long press shows the bubble, which stays the show duration after the lift, and a tap does
    not;
  - a touch elsewhere hides it;
  - the tap and manual modes;
  - the timing resolves caller, then theme, then default;
  - through `build_ui`: the runtime keeps the clock between frames, records are forgotten at
    rest, and `open` decides alone.
- `frus-shell` `tooltip_timing_tests`, through the driver's real press and release events:
  - a tap shows a tap-mode tooltip for its show duration;
  - a tap shows nothing in the long-press mode;
  - a touch elsewhere hides a shown one.

## Not done

- `enableTapToDismiss` (a tap on the bubble itself dismisses it) is not here: the bubble is not a
  hit target.
- `verticalOffset` and `preferBelow` are still constants in the placement (see the roadmap).
- No device check yet. The long-press path is J887's, already verified on a device; the tap mode
  relies on the lift producing a frame, which it does because the hovered widget changes.
