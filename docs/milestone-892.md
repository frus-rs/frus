# Milestone 892 — PresenceList.separated, and reconciling the "no AnimatedList" gap

The stability audit listed `AnimatedList` / `SliverAnimatedList` as missing (T-50): "no animated
insert/remove of list items — reorder and swipe-dismiss exist, programmatic animated add/remove
doesn't." Looking at it showed the core is **already built**: [`PresenceList`](../crates/frus-widgets/src/presence.rs)
(milestone 785) is exactly an animated keyed list — a removed item folds away where it was, the items
under it close the gap, new items arrive (staggered, if asked), each with an `enter`/`exit`
transition, and an item is kept by value for as long as its exit lasts. It is the declarative form of
AnimatedList: the view is rebuilt from state each frame, so an insert or remove is a change in the
item list, and the diff against the previous frame drives the animation — no imperative
`insertItem`/`removeItem` controller needed. So T-50's main claim was overstated.

What was genuinely missing is the **separated** form — a separator between each pair of items — which
the audit also asked for and which `ListView::separated` (milestone 890) had just added for the
non-animated list.

## Design

`PresenceList::separated(items, key, item, separator)` interleaves each item with the separator that
follows it, as two keyed entries: `Item(x)` and `Separator(x)`, both carrying the source item (the
separator so it can be built from it), keyed by the item under distinct roles so they never collide.
There is no separator after the last item.

Because the separator is a keyed entry of its own, keyed by **its** item, the presence engine handles
the edge cases for free: remove an item and the separator that followed it leaves with it (same item,
so it exits on the same frame), the survivors closing over the room both left; add an item and its
separator arrives with it. Nothing special is needed in `separated` — it builds the entries and hands
them to `PresenceList::new`, which already does the keying, the keep-during-exit and the layout.

## Testing

Two tests over the existing presence harness: three items draw `item, separator, item, separator,
item` (a separator between each pair, none after the last); and removing the middle item, stepped past
the exit, leaves `item, separator, item` — the removed item's separator is gone, not left as a stray
line between the survivors.

The remaining T-50 residual is `SliverAnimatedList` (animated items in a sliver/scroll context):
`PresenceList` is a column or row, reachable inside a `SingleChildScrollView` but not virtualised. Left
for a later milestone.
