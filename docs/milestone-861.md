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

### A drag across a scrim is not a tap on it

With the page's list out of reach, nothing takes a finger dragged across a dismissible scrim,
and its release used to land on the barrier and close the dialog: the shell clicks when press
and release land on the same target. In the reference a barrier listens for a tap, which a
drag past the slop is not. The shell now remembers a finger that came down on a barrier
(`Ui::is_overlay_barrier`, a new list of the frame's barriers) and lets the press go once the
pointer has moved past the touch slop, with a finger or a mouse: the reference's tap takes the
same slop for every kind of pointer, so a hand that shakes a little on a click still closes the
dialog, and a mouse dragged across the scrim does not.

### What holds the page: modals and menus, not popovers

A window cover is laid by every overlay with a dismissal, whatever its placement: a dialog, a
drawer, a menu, but also a popover and a persistent rich tooltip, whose barrier is there only to
take the press that closes them. Only some of them hold the page still:

- a **modal** (a scrimmed placement) and a **menu** (an anchored overlay that traps the focus,
  `Widget::overlay_traps_focus`, which every menu, dropdown menu, context menu and command
  palette of the library does) hold the whole page behind their window barrier, as the
  reference's dialog and popup routes take the page's input;
- a **popover** or a **persistent rich tooltip** (dismissible, no focus trap) takes the press
  that closes it and nothing else: the page behind its barrier still scrolls, hovers, drags and
  answers a long press, as before this milestone. Its own box still covers what is under it.

`BehindCover::blocks` says which. `Ui::page_holds` counts the covers that hold the page.

### A drawer keeps its own drag

A drawer or a side sheet that closes under a swipe (`Drawer::drag_to_dismiss`) is its own drag
detector: it answers `pan_axis`, so its entry is registered in the page's walk, before the cover
its overlay lays later. Cut off with the rest of the page, the swipe found nothing and the panel
could no longer be dragged shut. Each overlay now carries the widget that declared it (its
*host*), and `pan_at` keeps the host's own entry under its cover.

### A gesture under way is given up when a modal opens over it

A finger already scrolling the page (or dragging anything on it) when a modal or a menu opens —
a long press on a row that opens a dialog, a timer — went on moving the page under the scrim:
the drag was decided at the press, before the cover existed. The shell now notes how many covers
held the page at the press, and once more of them hold it, cancels the gesture as a cancelled
touch is (the offset settles where it is, nothing flings, the release is no tap).

### Hover behind an anchored menu

The window-wide barrier round an anchored menu blocks the wheel, drags and long presses on the
page, but not hover: in a menu bar, the pointer coming onto another word behind the open menu
switches menus (`menubar::tests::hovering_another_word_switches_menus` caught this), as menus
that hold no modal barrier let it. A modal's scrim and every overlay's own box do hide the
regions behind them (`BehindCover::hides_hover`).

### Behaviour during the exit animation

A closing dialog is still in the frame until its progress reaches zero, and it keeps covering
the page until then, as its dismissal barrier already did. The reference lets presses through
a modal barrier while its route animates out; frus's overlays carry a progress, not a
direction, and the exit lasts a fraction of a second, so this is left as it is (see below).

## Evidence

Tests written first, run against the unchanged frame, then against the fix.

`crates/frus-widgets/src/modal_cover_tests.rs` (11 tests, `build_ui`). A probe widget registers
itself in every registry reachable from the generic walk (long press, drag, drag source, drop
target, reorderable, pointer listener, hover region, pan) under a page that scrolls, with a
dialog whose panel holds a short list and another probe. Before the fix, at a point on the
scrim, **every one** of `scroll_hit`, `scroll_chain`, `long_press_at`, `long_press_target_at`,
`draggable_at`, `drag_source_at`, `drop_zone_at`, `reorderable_at`, `reorderables_at`,
`pointer_listeners_at`, `hover_regions_at` and `pan_at` answered with the page's entry; so did
`interactive_at` for an `InteractiveViewer` and `dismissable_at` for a `Dismissible` behind the
dialog, and the page's list was in the chain behind the dialog's own (2 areas instead of 1).
Nine of the eleven tests failed; the two that passed check the closed dialog and the tooltip.
Bug 5 was real: a press on the scrim of a `Dialog` without `on_dismiss` returned the page
button's message (`Some(3)`), and so did one on a drawer's scrim under
`drawer_barrier_dismissible(false)`. After the fix all eleven pass.

`crates/frus-shell/src/modal_scroll_tests.rs` (5 tests, the shell's `Driver`, an application's
`view` with a `ListView` page and a `Dialog` holding a `ListView`, the wheel through
`wheel_scroll` and the finger through the shell's pointer path). Before the fix one notch of the
wheel on the scrim moved the page by 120 px, in both the dismissible and the must-be-answered
dialog. After it: the page stays at 0 under the wheel and a finger on the scrim, the dialog's
own list scrolls under both, the page scrolls again once the dialog is closed, a tap on the
scrim closes only the dismissible dialog, and a drag across it closes neither.

The full check: `cargo fmt --all`; `cargo clippy --workspace --all-targets -- -D warnings`;
`cargo test -p frus-widgets --lib` (2677 passed, 1 ignored); `cargo test -p frus-shell --lib`
(723 passed, 5 ignored); `cargo clippy -p frus-shell --target aarch64-linux-android --no-deps -- -D
warnings`; `cargo doc --workspace --no-deps` under `-D warnings`. Goldens (`frus-test`, advisory):
all pass but `custom_shaders::gradient_noise_matches_golden` (1098 pixels over the tolerance),
which draws a shader and no overlay and no input; this milestone changes no painting.

A review then found four holes, each now covered by a test: a drawer that could no longer be
dragged shut (`a_drawer_that_closes_under_a_swipe_keeps_its_drag`, and through the shell's
`pan_target`, `a_drawer_still_closes_under_a_swipe`); popovers and persistent rich tooltips
that froze the page (`a_popover_takes_the_press_that_closes_it_and_nothing_else`,
`a_persistent_rich_tooltip_leaves_the_page_scrolling`); a page scroll under way that went on
under a dialog opened meanwhile (`a_scroll_under_way_stops_when_a_dialog_opens_over_it`); and a
mouse drag across the scrim that still closed the dialog
(`a_mouse_drag_across_the_scrim_closes_nothing`). These four were written with their fixes and
were not run against the build without them.

## What was not done

- **Not checked on a phone or in a browser.** The fix is in the frame's point queries, shared
  by every platform, and the end-to-end tests drive the shell's real pointer and wheel paths
  (`Driver`), but no device run was made.
- **The exit animation still blocks** the page for its fraction of a second (above).
- `focus_hit` keeps its own rule (above).
