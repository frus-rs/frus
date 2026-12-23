# Milestone 994: continuous corners

Issue #598, first part. A rounded rectangle joins each straight edge to a quarter circle, so
the curvature jumps from nothing to `1 / r` where they meet. At large radii the eye catches
that jump. Apple's platforms draw cards, buttons, sheets and app icons with corners whose
curvature rises gradually instead, and no radius on a rounded rectangle gives that look.

## The curve

`Path::rounded_superellipse(rect, radius)` is the reference's `RSuperellipse`, ported from its
engine (`round_superellipse_param.cc`, and the web version of the same file).

- **Each corner is two octants.** Each octant is a piece of the superellipse
  `|x/a|ⁿ + |y/a|ⁿ = 1` that runs into a circular arc closing the corner.
- **The exponent and the joint are read off the reference's table.** The reference fitted
  that table to the platform's corners. It is indexed by how long the side is against the
  radius. Past the table's end, both values follow its straight line.
- **The arc's middle sits on the diagonal** at `1 - cos 45°` of the radius in from the corner,
  where a circular corner's middle sits. Either side of it, the continuous corner leaves the
  edge sooner and comes round more gently, inside the arc.
- **Corners of different radii** share each side in proportion to their radii, as the
  reference does. A corner never takes more room than it has along either side, and a corner
  of no radius is square.
- **Conics.** The reference draws each superellipse piece as two conics. A `Path` here has no
  conics, so each one is halved until its weight is within a thousandth of one, and the halves
  are drawn as quadratics. Halving a conic is exact. The error left is far under a hundredth of
  a pixel at any size a screen shows.

The unit tests check the path against the reference's own test points:
- the square with corners of 5;
- the almond with radii of 99 and 1;
- the wide box with two sharp corners;
- the very long box.

Each test point must be inside the path, and the same point moved two hundredths of a pixel
outward must be outside it. "Inside" allows five thousandths of a pixel, because the
reference's almond point is itself two ten-thousandths outside its own analytic circle.

## Where it is reachable

- **`ShapeBorder::superellipse(radius)`**, the variant `ShapeBorder::RoundedSuperellipse`. It
  works for any widget that takes a shape: card, dialog, button, chip, menu, sheet.
  - `Scene::draw_shape` fills the curve.
  - It strokes the edge inside the outline, as the reference's `RoundedSuperellipseBorder`
    does.
- **`BoxShape::RoundedSuperellipse`** for a `Container` or a `BoxDecoration`. The reference
  says the same thing with a `ShapeDecoration` around a `RoundedSuperellipseBorder`.
  - A flat fill is one path.
  - A gradient is painted square in a layer cut to the curve.
  - A picture and a blended background are cut the same way.
  - A border is a band between the curve and the curve inset by each side.
  - `Container::clip()` cuts the children to it.
- **`ClipRSuperellipse::new(radius)`** clips any child, the reference's `ClipRSuperellipse`.
- **`ClipShape::RSuperellipse(radius)`** is a layer's shape. It is inscribed in the layer's
  clip, like `RRect`. The GPU compositor draws it as a path mask. When the walk finds the box
  partly cut away, it hands over the path of the whole box instead.

## Shadows and splashes

`ShapeBorder::corner_radius(rect)` gives the corners a shadow or an ink splash takes under a
shape:
- for a rounded rectangle, its own corners;
- for continuous corners, the same radii, since a blur or an ink clip cannot tell the two
  apart;
- for a bevel, none.

The widgets that took `as_rounded(..).unwrap_or(ZERO)` for their shadow now call it. Without
it, a card with continuous corners would cast a square shadow.

## Checks

- **Unit tests:**
  - `rsuperellipse`, 6 tests on the curve;
  - a decoration test: path fill and border, the gradient layer, and no radius taking the
    plain rectangle;
  - a clip test: the layer's shape, and a box cut by the window getting a path.
- **Goldens, all looked at:**
  - `rsuperellipse_against_arc`: the curve filled, with the arc's outline over it and the
    rounded rectangle alongside;
  - `rsuperellipse_fill_border_clip_shape`: a gradient with a border, a clipped striped child,
    and an outlined card.
- **Pixel test:** a layer cut by the compositor keeps its middles and loses its corners. A
  little short of the radius in from the corner, it has already left the edge, while the arc's
  clip next to it has not.

## Left for the rest of #598

- The iOS pull-down menu: `CupertinoMenuAnchor`, `CupertinoMenuItem` and `CupertinoMenuDivider`.
- The iOS look of `ExpansionTile`.
- **Shadows follow the rounded rectangle**, not the curve. A blur cannot show the difference.
- **Transformed layers.** A layer clipped with continuous corners and transformed in the same
  layer is cut in screen space. The walk never builds such a layer: a clip and a transform are
  separate layers.
