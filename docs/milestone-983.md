# Milestone 983 — A long list whose items animate in and out

Audit item T-50 was "no AnimatedList / SliverAnimatedList". Milestone 892 found that the first
half already existed: `PresenceList` (milestone 785) is an animated keyed list, in its
declarative form. An item removed from the list plays its exit where it was, and an item added
plays its entrance. What it left was the second half. `PresenceList` is a column, so it builds
every item. A long list (a feed, an inbox, search results) could have virtualisation or animated
items, not both. This milestone gives it both.

## `ListView::presence`

```rust
ListView::presence(tasks, |task| task.id, |task| TaskRow::new(task))
    .stagger(0.03)
```

- It is a `ListView::builder` whose row count and rows come from a `PresenceRows`, kept beside
  `PresenceList` in `presence.rs`.
- When the list is built (`build_in`, where the runtime is reachable), the rows ask the runtime
  what to show with the same `list_to` as `PresenceList`. The answer is the items now, merged
  with the ones still playing their exit, each with its progress.
- The row count the virtual list reads is the length of that answer. The row at an index is
  the item built and wrapped in its transition (`present`: slide, scale, opacity and the size
  factor), exactly as in `PresenceList`.
- The list answers `switches()`, so the runtime keeps the leaving items under its identity
  while it is in the tree, and forgets them once it is not.
- Rows are built on demand, as in any `ListView::builder`. A variable list measures a row each
  time it is built, so a row unfolding or folding is measured at its current size, and the rows
  after it move with it.
- `enter`, `exit`, `stagger` and `appear` set the motion, as on `PresenceList`. On a list not
  made by `presence` they do nothing, as `estimated_extent` does nothing on a list that is not
  `builder`.

### Why not the reference's imperative form

The reference's `AnimatedList` is driven through its state: `insertItem(index)` and
`removeItem(index, builder)`, where the removed item's builder is handed in at that moment.
Here the view is rebuilt from the application's state, so an insert or a removal is simply a
change in the items. The list compares keys with the previous frame, and it keeps a removed
item's value itself for as long as its exit lasts. Nothing has to be kept in step by hand, and
there is no index to get wrong.

## Tests

`list::presence_tests`, 4 tests:

- a removed row stays in its place and takes no tap while it folds away, the row under it moving
  up; then it is gone and the row under it is in its place;
- an added row unfolds, pushing the rows under it down, and ends at its full extent;
- in a list of 5000 items with one leaving, only rows near the window are built (all below 20),
  the leaving one among them;
- with reduced motion, a removed row goes at once.

The tests were checked against one mutation, the rows never asking the runtime what to show
(no `refresh`). Three of the four then failed. The reduced-motion test passed, as it should:
without motion, a removed row goes at once either way.

## Left

- Keeping the offset when a row folds away above the window: `hold_position` covers items that
  arrive or leave before the rows in view, with keys and `find_child_index`, and a presence list
  does not wire them yet. Done in [milestone 984](milestone-984.md).
