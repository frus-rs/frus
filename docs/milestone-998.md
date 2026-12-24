# Milestone 998: sliver modifiers, viewport-filling and prototype lists

Issue #600, first half. A box can be faded, hidden, kept offstage, made to ignore input or
inset by the safe area. A `CustomScrollView` piece could not. This milestone adds the
reference's sliver versions of those modifiers, plus two lists whose items take their
extent from somewhere else. The reorderable list and the tree as slivers are the second
half (milestone 999).

## The API

- **`SliverOpacity::new(opacity, sliver)`** fades a whole piece.
- **`SliverAnimatedOpacity::new(opacity, duration, curve, sliver)`** fades it toward each
  new opacity. It starts at its first opacity with no animation.
- **`SliverFadeTransition::new(opacity, sliver)`** fades it by a value the application
  drives itself, as the box `FadeTransition` does.
- **`SliverIgnorePointer::new(sliver).ignoring(bool)`** lets input pass through a piece.
- **`SliverOffstage::new(sliver).offstage(bool)`** takes a piece out of the view.
- **`SliverVisibility::new(sliver)`** shows or hides a piece. It has `visible`,
  `maintain_size`, `maintain_interactivity`, `maintain_semantics` and `replacement`, as the
  box `Visibility` does.
- **`SliverSafeArea::new(sliver)`** insets a piece by the system's insets. It has `edges`
  and `minimum`, as the box `SafeArea` does.
- **`SliverFillViewport::new(count, build)`** (or `::children`) gives each item a share of
  the viewport, `1.0` by default. With `pad_ends` (on by default) the first and last items
  are centred.
- **`SliverPrototypeExtentList::new(prototype, count, build)`** (or `::children`) makes
  each item as long as a prototype. The prototype is laid out and never drawn.

The faded pieces also take `always_include_semantics`.

## Effects are groups

Each modifier is an *effect* on the children its piece places. A piece's children are
placed one after the other, so the children under one effect are a run. When the view walks
its children, it opens a group where a run starts and closes it where the run ends.
Effects nest, outermost first. Closing a group:

- **Opacity.** What the run painted is drained into one layer at the effect's opacity, as
  the reference's sliver opacity paints its child into one opacity layer. A card's
  background and its rows therefore fade together: the background does not show through
  the text. At an opacity of zero nothing is painted. The piece still takes input, as in the
  reference, and is dropped from the accessibility tree unless `always_include_semantics`
  is set.
- **Barrier.** What the run registered is held back by the same `ModalBarrier` code the box
  modifiers use. Ignoring input drops input targets. Hidden-with-size drops the paint, and
  also the input and accessibility entries unless asked to keep them.
- **Surface.** The safe area's group installs the surface with its edges removed while its
  children are laid out and walked. A piece inside is told those edges are taken care of,
  as it would be inside a box `SafeArea`.

A pinned header inside an effect is raised over later pieces, as before. Since its run is
one layer by the time it closes, the whole group is raised.

## Hidden pieces

- `SliverOffstage` returns no geometry and lays nothing out, as the box `Offstage` does.
  The reference still lays the child out offstage. Nothing here keeps state across that.
- A hidden `SliverVisibility` without `maintain_size` lays its replacement out under its
  own id, or nothing.
- With `maintain_size` the piece is laid out and its group is closed without its paint.

## The animated fade

The runtime gathers animated values by walking a widget's children. The pieces of a scroll
view are not children, so it now also walks a view's pieces. Each animated fade is gathered
under the id its piece is laid out with. Its value then moves the way a box
`AnimatedOpacity`'s does, and the layout reads it with `value_or`.

## Lists

- `SliverFillViewport` is a list whose items are `fraction × viewport` long. With
  `pad_ends` it has `((1 − fraction) / 2) × viewport` of room before the first item and
  after the last (`sliver_fill.dart:74`). That room is clamped to nothing at a fraction of
  one or more.
- `SliverPrototypeExtentList` lays its prototype out once, under an id of its own beside
  the list's, and gives every item that extent.
- Both reuse the list layout, which now takes the item extent as an argument. The padding
  layout is now shared by `SliverSafeArea` and `SliverFillViewport`.

## Tests

`sliverfx.rs` has seven tests:

- an opacity group is one layer, and at zero is not painted but still takes taps and room;
- the animated fade starts settled, is at 0.5 halfway and is not painted on arrival;
- an ignored piece is drawn and takes no taps;
- offstage closes up, a replacement stands in, and maintain-size keeps the room without
  paint or taps unless interactivity is kept;
- the safe area insets by the surface's padding, tells the pieces inside, and honours
  `edges` and `minimum`;
- viewport-filling items are 200 of a 400 viewport at 0.5, with 100 before the first, or
  none without `pad_ends`;
- prototype items take its 30 points, and it is not drawn.
