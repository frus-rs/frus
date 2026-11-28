# Milestone 857 — What was not built is not walked again to be checked

## Objective

L-042: every frame walks the whole widget tree. Milestone 822 built the component whose state
changed alone, milestone 853 laid out the path from it to its layout root, and milestone 856
gave back what every other component painted and registered. What milestone 856 measured as
left, at a thousand rows with one changing, was two walks that only *checked* that nothing
had changed, and still visited every widget to do it:

1. **The layout fingerprint of the root that changed** (`relayout::hash_node`): to know
   whether the root's layout could be reused, and to know it had to be laid out again, every
   widget of the root's content was hashed, each frame — the larger half of the frame.
2. **The survey of each kept component** (`Builder::survey`): before giving back what a row
   painted, every node of the row had its interaction state (hovered, pressed, focused, a
   value or a colour in flight, a splash...) read from the runtime and hashed.

This milestone makes both proportional to what changed, the way retained render objects only
lay out and paint the nodes that were marked dirty.

## Design

### A kept component's layout fingerprint is taken as it was

A component's subtree is the same objects with the same configuration while its built mark
stands (milestone 856: the mark moves whenever anything under it is built). The fingerprint
walk now hashes each component's subtree on its own and adds it to its parent's as one
number, and keeps that number (`Fingerprints`, in the `LayoutCache`) under:

- the component's **mark**, and
- **what the walk carries into it** (`Ambient`): the theme, the surface (`MediaQuery`) and the
  reader's font size, the shell (`ScaffoldInfo`), the scrolling behaviour and the locale.
  The theme and the surface are compared by value, and each distinct value met lately gets a
  token: equal themes share a token, so a theme made again with the same values (a frame of
  the shell) does not count as a change, and a theme is compared once per root and per scope
  rather than once per component.

When both match, the component's number is used and the walk does not go into it. A
component whose mark moved is walked; the components inside it that were not built are found
in the cache in turn. At a thousand rows with one changing, the walk visits the path down to
the rows, takes 999 numbers, and walks one row.

What a fingerprint reads besides the configuration and what came in from above is the
runtime: an animated size or padding, a share of the parent in flight, a sheet's extent, a
dismissal closing its gap, a size following its child, a text style in flight
(`ui::layout_reads_runtime`, next to `effective_style`, which is where those are read). A
subtree holding one of those has no fingerprint to keep — it is walked every frame, and the
components inside it that hold none are kept. A layout builder with no identity still makes
the root volatile, as before.

Entries are forgotten when the cache holds more than 4 096 and no frame has reached them for
600 frames: a component kept whole inside another is not reached while the outer one is, so
an entry cannot be dropped the first frame nobody asked for it.

### A kept subtree's statuses are known from the log of changed states

The runtime holds interaction state by widget. So instead of asking each node of a kept
subtree for its state, each frame starts by digesting, widget by widget, everything the
runtime holds that a node's status or the survey reads (`Runtime::status_parts`: the hover,
focus and press progressions, the opacity, a value in flight and whether a drag placed it, a
colour, a radius, a transform, an offset or a text style in flight, the scroll offset, the
splashes, a selection area's ranges and handles, the hovered, pressed and focused widget with
the pointer's position, the caret, the selection, the composition and the caret's blink, the
thumb a drag took, a drag over, the selection handles and bar). The widgets whose digest
changed since the last frame are written down in a log (`StatusWatch`). A widget the runtime
holds nothing for has no digest: its status follows from its configuration.

A component given back (milestone 856) now also keeps the widgets of its subtree (sorted) and
the pass at which their statuses were last known to come to what it was painted from. The
next frame, if its entry is under the same mark and the log names none of its widgets since
that pass, its statuses are those, and the survey is not run: the check costs a look at the
frame's few changes, not a visit of its nodes. When the log was cut since (it keeps 1 024
changes), holds more than 64 changes to read, or names one of its widgets, it is surveyed node
by node as before — and, the survey finding the same statuses, it is known again from there.
A subtree that paints from outside the tree (`paint_source`) is always surveyed.

### Checked in every debug build

A cache that answers for a walk can only be wrong silently. So in debug builds — every test
of the workspace — each kept fingerprint is computed again from the subtree and must be the
one kept, and each subtree whose statuses were known from the log is surveyed anyway and must
come to the same statuses and the same number of rectangles; a difference panics, naming the
widget. Release builds take the cache's word.

## Alternatives rejected

- **Dirty bits set on build and propagated up** instead of keys checked at the door. The marks
  of milestone 856 are already those bits for the configuration; what the fingerprint and the
  survey read besides it (a theme, a surface, a runtime animation, a hover) is not set by a
  build, and a bit for each would have to be set from every place that changes one of them.
  Checking the key at the door, and the log for the runtime's state, covers them without
  hooking every writer.
- **Writing down status changes where they happen** (in every setter of the runtime). There
  are dozens of them, and one forgotten is a picture that stops following its state. The
  digest is taken from the runtime's own maps, once per frame, in one function, checked by
  every debug build.
- **A set of widget identifiers per kept subtree in a hash set.** A sorted vector is half the
  memory and, for the rows such a subtree holds, as fast to search.
- **Keeping the layout fingerprints of the components a frame did not reach for a single
  frame**, as the paint cache does. A row kept inside a kept screen is not reached, and would
  be fingerprinted again on the first change after any quiet frame.

## Numbers

`cargo test -p frus-shell --release _cost -- --ignored --nocapture --test-threads=1`, Windows
laptop, release profile without LTO (`CARGO_PROFILE_RELEASE_LTO=false`,
`CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`, as milestones 853 and 856). "Before" is the tip of
milestone 856 with only a timer around the surveys added (`PaintCache::last_survey_time`,
`Driver::survey_time`), so that both binaries report the same phases; the before binary's
`one_row_cost` line did not print the surveys. Medians of 100 frames (`one_row_cost_*`) and 300
ticks (`rebuild_cost_*`). Two sessions: one while other builds ran on the machine (after,
before, after, back to back), and one later when it was quieter (before, then after). Read
each session on its own.

One row's own state changes each frame among a thousand `ListTile` rows (`one_row_cost`):

| | `build_ui` | layout fingerprints | paint and register | of which surveys |
|---|---|---|---|---|
| before, loaded | 37.1 ms | 22.8 ms | 14.2 ms | (not printed) |
| after, loaded | 6.5 / 6.9 ms | 0.68 / 0.73 ms | 5.6 / 6.0 ms | 0.52 / 0.58 ms |
| before, quieter | 21.9 ms | 13.3 ms | 7.9 ms | (not printed) |
| after, quieter | 4.2 ms | 0.43 ms | 3.7 ms | 0.37 ms |

The fingerprints are 30 times cheaper, and the frame five times. Per frame, 1 000 subtrees are
given back and one painted, as in milestone 856; the layout fingerprint takes 1 000 rows as
kept and fingerprints the one that was built.

The counter ticking above a thousand rows (`rebuild_cost`, whose `layout` is the whole of
`build_ui`):

| | `build_ui` | layout fingerprints | surveys |
|---|---|---|---|
| before, loaded | 147 ms | 22.7 ms | 7.5 ms |
| after, loaded | 115 / 104 ms | 1.2 / 1.1 ms | 0.59 / 0.56 ms |
| before, quieter | 83 ms | 13.4 ms | 4.2 ms |
| after, quieter | 73 ms | 0.62 ms | 0.35 ms |

Both checks fell by a factor of twelve to twenty, but this frame stays expensive, and not for
either of them: the counter is a paragraph that wraps, so its new digits are a new measurement
key and the rows' layout root has to be laid out again. A run with the layout's own timer
(`rebuild_cost_of_one_leaf_tick_among_a_thousand_rows`, after) gives 63 ms of `build_ui`, of
which 59 ms are the layouts — building the layout tree of ten thousand nodes, matching it
against the memo, computing and rounding (milestone 853) — and 0.6 ms the fingerprints;
1 001 subtrees given back and one painted, 2 002 fingerprints kept and 2 taken (the content
is fingerprinted under two roots). In the row measurement the title that changes is cut with
an ellipsis rather than wrapped, so it has no measurement key, the root's fingerprint does not
move and the layout is reused whole.

At forty rows the one-row frame is small either way and the load decides more than the change
does: 0.6 to 2.8 ms of `build_ui` after, 0.9 to 2.2 ms before; the fingerprints 0.2 to 1.0 ms
after, 0.5 to 1.2 ms before.

## Tests

- `frus-widgets` (`relayout.rs`), each comparing the kept cache's rectangles with those of a
  cache that keeps nothing: a frame in which nothing changed takes every row's fingerprint as
  kept (30 of 30); a new theme reaches kept rows (none kept under it, and an equal theme as a
  new value shares the old one's token); the reader's font size and a new surface reach them;
  new constraints lay kept rows out anew with their fingerprints kept; a sibling growing by its
  own state moves the kept rows (10 kept, 1 taken again); a text style in flight around kept
  rows gives a new layout at every step; a layout builder inside a kept component follows its
  constraints; a size in flight is never kept, while the row beside it is.
- `frus-shell` (`fingerprint_tests.rs`, through the shell's frame, each compared with the same
  frame laid out and painted from nothing — layout cache, fingerprints, nested layouts and
  paint cache emptied): one row's state changes among forty and the others keep their
  fingerprints; a row that grows moves the kept rows below; a new theme, a narrower window and
  a new text size reach the kept rows; a press held on a kept row and let go. `Driver` gained
  `layout_prints`, `survey_time`, and, for tests, `forget_layout` and `set_text_scale`.
- The debug checks above run under every test of the workspace.
- `cargo test -p frus-widgets --lib` and `cargo test -p frus-shell --lib`: 2 658 and 703 passed (5 ignored, the measurements); workspace clippy, the Android clippy of `frus-shell` and the strict documentation build are clean.

## Not done

- **The walks that remain proportional to the screen**, cheap per node but each a visit of
  every widget: the walk that builds components (`build_deferred`), which visits every node to
  find the ones marked; the building of the layout tree of a root that has to be laid out
  again (`build_layout`), and the matching and rounding of milestone 853; the paint walk down
  to the kept rows, which still looks up each row's entry, hashes its rectangles and gives
  back (copies) what it painted.
- **A root that has to be laid out again still costs its whole size**: at a thousand rows, a
  wrapping paragraph whose words changed above them (the counter of milestone 822) costs 59 ms
  of layout, building and matching ten thousand nodes, though only the path to the paragraph
  is computed. This is now most of what such a frame costs.
- **What is not kept stays as before**: a subtree whose layout reads the runtime (a size or a
  padding in flight, a sheet, a dismissal) is fingerprinted every frame; a subtree that paints
  from outside the tree is surveyed every frame; everything milestone 856 does not keep (a
  scroll area, a list, a stack, a custom layout, an overlay, a continuous animation) is
  painted every frame.
- **A status change anywhere costs a look at the log for every kept subtree reached** that
  frame — a few comparisons each. A frame with more than 64 changes since a subtree was last
  checked surveys it node by node.
- The numbers are from a loaded laptop; the phone was not used.
