# Milestone 957 — Tooltip timing on a phone

## Objective

911 (tooltip timing, audit T-52) joined the main line with the other December branches. Its
notes said it had no device check yet, and that a hold inside a scrolling list now earns a
tooltip, a case none of its tests drove. Both are covered here.

## On the phone

A temporary probe in `frus-hello` (not committed) showed three tooltips on bare labels, which
are no press targets: one in the tap mode, one in the default long-press mode, and one at the
top of a 120 px `SingleChildScrollView` longer than its viewport. It ran on an Android 10
phone, from a debug APK. Each touch was one injected gesture (`input tap` or a still
`input swipe`). The bubble was found by its colour in screenshots of the whole screen.

- **Tap mode.** A tap showed the bubble above the label. It was still there 1.4 s after the
  lift and gone by 3 s, which fits the 1.5 s show duration.
- **Long-press mode.** A tap showed nothing. A one-second hold showed the bubble, which was
  still there just after the lift and gone 2.8 s later.
- **A touch elsewhere.** With the tap-mode bubble showing, a tap on empty space took it away.
- **In the scrolling list.** A one-second hold showed the bubble above the label, while the
  finger was down and just after the lift. Scrolling the list showed none.
  - The first try showed nothing. Eight further tries showed the bubble every time: five
    with debug logs (three of them right after a cold start) and three without them, each
    right after a cold start. The miss was not seen again and is not explained.
  - The logs confirmed the path 911 describes: with the finger in the list, no press target
    is hovered, the finger is inside the label's box, and when the long-press clock runs out
    the list's drag has not moved, so the hold counts.

## The test driver

The shell's test driver had no way to run a finger's tooltip clock: only the window loop
polled it, against the real clock. `Driver::tooltip_dwell_deadline` now runs it as if the
long-press delay had passed, as `hold_deadline` does for the long press. To make that
possible, the shell's poll takes the time it checks against.

Two tests in `tooltip_timing_tests` use it:

- a hold on a long-press tooltip shows the bubble, and it stays after the lift;
- the same hold on a tooltip inside a scroll view longer than its viewport.

## Left open

- The rest of the December branches, from 912.
