# Milestone 993: pull to refresh in the Apple style

Issue #597. `RefreshIndicator` drew the Material ring on every platform. On iOS, pulling a
list down opens a gap above the first row with an activity indicator in it. Once released,
the spinner keeps turning there until the refresh completes.

## The control

`CupertinoSliverRefreshControl` is a sliver for a `CustomScrollView`. Put it first, or after a
`CupertinoSliverNavigationBar`.

- **It draws in the gap a pull opens.** A view pulled past its start now gives its first sliver
  a negative overlap, as the reference's viewport does. The control paints over the gap in
  front of it while taking no room in the view.
- **Its states** are the reference's `RefreshIndicatorMode`:
  - `Drag`: pulled, but not far enough yet.
  - `Armed`: pulled past the trigger distance (100 by default).
  - `Refresh`: the application is working.
  - `Done`: the gap is closing.
  - `Inactive`: the control is ready for the next pull once less than a tenth of the trigger
    distance is left.

  Several states can be passed through in one frame, as in the reference.
- **Asking.** The `on_refresh` message is sent once, as the pull passes the trigger distance,
  with the reference's medium haptic impact. The control then holds `indicator_extent` (60 by
  default) of room in the view for as long as the tree is rebuilt with `refreshing(true)`.
- **Who decides it is over.** Like `RefreshIndicator`, the application's flag decides, not a
  future. For one frame after asking, the control waits, because the application has not had
  the message yet. A refresh that the application answers at once goes straight to `Done`.
- **No jump.** When the control takes or lets go of its room, the view's offset moves by as
  much, as the reference's scroll offset correction does. This reuses the corrections of
  milestone 717. When the room is let go, the view is left past its start and springs back
  from there, and that spring is the gap closing.
- **The indicator** is the reference's:
  - the spinner sits 16 below the top of the gap, with a radius of 14;
  - its ticks appear one by one as the pull grows, while it fades in over the first 35% of
    the pull;
  - it turns once armed, and shrinks as the gap closes.

  `builder(|state| ...)` replaces it, and receives the mode, the room, and both distances.
  `no_indicator()` draws nothing.

## Headers during a bounce

The negative overlap changes what headers do when a view is pulled past its start. A pinned,
floating or scrolling header first in the view now stays at the top, and the gap opens under
it, as in the reference. Before, it was pulled down with the rest. A header that stretches
(milestone 992) still grows into the gap.

## The adaptive form

`RefreshIndicator::adaptive(child)` is the reference's `RefreshIndicator.adaptive`. Under a
theme whose platform is iOS or macOS, the Apple-style spinner takes the ring's place, turning,
with no disc. It moves and scales as the ring does. Everywhere else it is the ring.
`paint_refresh` now takes the clock that turns it.

## Not done

- **Snapping during the drag.** The reference corrects the offset in the frame where the
  control arms. Here the correction lands one frame later, which the eye does not see.
- **A control anywhere but at the top level of the view.** Inside a `SliverPadding` the
  control draws, but it does not hold room.

## The example

Run `cargo run -p frus-demo` and open the Apple-style page. Its view now bounces on every
platform. Pull it down past the bar: the spinner holds a gap for 1.5 seconds, then the page
says "Refreshed."

## Tests

- `cupertinorefresh::tests` (7): the state machine and the defaults:
  - a short pull, then a full pull that asks once;
  - an application that answers at once;
  - no message;
  - the early reset to `Inactive`;
  - every indicator mode;
  - the order of the two distances.
- `sliver_refresh_tests` in frus-shell (5) drive a finger through the bouncing physics:
  - nothing is built before a pull;
  - a short pull drags and asks for nothing;
  - a long pull asks once and keeps exactly 60 pixels while working, then goes through
    `Done`;
  - a refresh answered at once never holds room;
  - a second pull asks again.
- `cupertino_sliver_refresh` goldens:
  - `cupertino_refresh_drag`;
  - `cupertino_refresh_armed`;
  - `cupertino_refresh_refreshing`;
  - `cupertino_refresh_done`;
  - `adaptive_refresh_indicator_ios`.
