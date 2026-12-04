# Milestone 890 — ListView.separated

The stability audit listed `ListView.separated` among the small widget gaps (T-55): a virtualised
list with a separator drawn between each pair of items — a divider, a gap, a date header — is a
staple of real lists, and the list had `new` (fixed extent) and `builder` (variable extent) but no
separated form.

## Design

`ListView::separated(count, item, separator)` is built on top of `builder`, not beside it: `count`
items are interleaved with `count - 1` separators into a single virtualised list of `2·count - 1`
entries, index `2k` the item `k` and index `2k + 1` the separator after it. So it inherits the
virtualisation for free — only the entries in view are built, and each entry's extent is measured
as it appears — and there is no trailing separator after the last item nor one before the first,
exactly as the reference's `ListView.separated`. An empty list builds nothing.

Both builders return their own widget type (`item(i)` and `separator(i)` may build different
widgets), so the interleaving closure boxes each into `Box<dyn Widget<Msg>>`; that is why
`separated` carries a `Msg: 'static` bound the other constructors do not — a trait object must
outlive the `'static` the list keeps its build closure for.

## Testing

Three unit tests lay a separated list out in a tall viewport and read the drawn order: three items
come out `item 0, sep 0, item 1, sep 1, item 2` (separators between, none at the ends); one item has
no separator; nothing builds nothing. The doc example builds one from a `Vec` with a `Divider`
between rows.

The other T-55 gaps (Form autovalidate-on-interaction, a generic `TweenAnimationBuilder`, `Flow`,
`TwoDimensionalScrollView`) remain for later milestones.
