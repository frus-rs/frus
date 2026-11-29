# Milestone 861 — An open dialog keeps the page behind it still

## Objective

With a dialog open, the wheel over its scrim scrolled the page behind it, and so did a finger
dragged across the scrim. A modal overlay is above the page: nothing that lands on it may reach
what it covers. This milestone finds every way the pointer reached the page under an overlay
and closes each.

## What was wrong

The frame (`Ui`) answers two kinds of question about a point.

- **Which press target is on top** (`Ui::hit`). Overlays are walked last, so their targets win,
  and a dialog that a press outside closes puts a window-wide target (its *barrier*) under its
  content. A press on the scrim therefore found the barrier, never the page.
- **Everything else**: which area scrolls (`scroll_hit`, `scroll_chain`), which viewer zooms
  (`interactive_at`), which detector takes a drag (`pan_at`), which slider or drag source or
  drop target or reorderable is under the finger (`draggable_at`, `drag_source_at`,
  `drop_zone_at`, `reorderable_at`, `reorderables_at`), which long press fires
  (`long_press_at`, `long_press_target_at`), which raw listeners and hover regions hear the
  pointer (`pointer_listeners_at`, `hover_regions_at`), which scrollbar wakes or is grabbed
  (`scrollbar_near`, `scrollbar_at`), which row swipes away (`dismissable_at`), which sheet the
  finger moves (`sheet_at`), which text a selection starts in (`text_stop_at`), and what a
  secondary tap passes through to (`hits_at`).

Each of the second kind searched its own registry for the topmost entry containing the point
and knew nothing of overlays. The page's entries were in those registries, under the point,
and nothing above them in the *same* registry hid them: a dialog's scrim registers no
scrollable. So the shell's wheel (`wheel_scroll`) and its finger scroll (`pointer_down`, step 3)
found the page's list under the scrim and scrolled it, and every other gesture above reached
the page the same way.

A second bug sat beside it. A modal overlay with **no dismissal message** — a `Dialog` without
`on_dismiss`, a `Scaffold` drawer with `drawer_barrier_dismissible(false)`, both meant for
something that must be answered — pushed neither the window-wide cover nor the barrier target.
A press on its scrim went straight through to the page's buttons, and the back gesture could
start on the page under it. The scaffold's test checked only that the scrim sent no message.

## The fix

### A cover remembers what is behind it

The walk already records where an overlay covers the pages (`overlay_cover`, milestone 642):
the window under an overlay with a barrier, and the overlay's own box. Each cover is pushed
**before** the overlay's content is walked, and overlays are walked after the whole page, the
one drawn last on top. So an entry registered before a cover was pushed is under that overlay,
and one registered after is on it (its content, or an overlay above it).

`Builder::push_cover` now pushes, with every cover, the lengths of the registries a pointer is
matched against at that moment (`BehindCover`) — the mirror of what a native view keeps
(`TargetCounts`, milestone 794) to know what was drawn over it. `Ui::behind(point)` finds the
topmost cover holding the point and returns those lengths, and every point query above starts
its search there (`on_top`). Where no overlay covers the point, every length is zero and
nothing changes. A list inside the dialog registers after the cover and keeps scrolling; a
dialog over a dialog hides the lower one's list under its own scrim.

The new registry needs nothing from the retained-subtree paths of milestones 853 to 857:
`overlay_cover` is among the registries a replay does not give back (`unkept_lengths`), and
covers are only pushed by `process_overlays`, after the page's walk, outside any boundary. The
two vectors are pushed together and nothing truncates either.

`focus_hit` is left as it was: a modal's focus scope (`focus_scope_start`) already keeps the
page's fields out of a click, and an anchored list that does not trap the focus (an
autocomplete under its field) must still let a press on its field place the caret.

### A modal always covers the window

A scrimmed placement (`Center`, `Left`, `Right`, `Bottom`, `Covering`) now always pushes the
window-wide cover and a barrier target, with the dismissal message when it has one and with
none when it must be answered: a target with no message swallows the press. Escape and Back
are unchanged: only a dismissal message is recorded for them (`top_dismiss`).

### Behaviour during the exit animation

A closing dialog is still in the frame until its progress reaches zero, and it keeps covering
the page until then, as its dismissal barrier already did. The reference lets presses through
a modal barrier while its route animates out; frus's overlays carry a progress, not a
direction, and the exit lasts a fraction of a second, so this is left as it is (see below).

## Evidence

<!-- filled from the runs -->

## What was not done

- **Not checked on a phone or in a browser.** The fix is in the frame's point queries, shared
  by every platform, and the end-to-end tests drive the shell's real pointer and wheel paths
  (`Driver`), but no device run was made.
- **The exit animation still blocks** the page for its fraction of a second (above).
- `focus_hit` keeps its own rule (above).
