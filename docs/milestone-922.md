# Milestone 922 — An Apple-style form

Part of the Cupertino family in the stability audit (T-54), on top of the grouped list (921).

## Objective

`CupertinoFormSection` and `CupertinoFormRow`, matching the reference's:

- a form section that is a list section for fields: its hairlines start at the text (no
  leading icons), its header and footer are 13 points in the secondary label's grey, and its
  rows are not cut to the card's corners unless asked;
- edge to edge, no room under the rows; inset grouped, 20 points either side and 10 below,
  whether or not there is a header;
- a form row with a prefix label in the body text in front, its control kept to the end of the
  line and the part that gives way when the line is narrow, a helper line in the body text and
  an error line in the destructive red at a medium weight under them, each held to the leading
  edge;
- 20 points of room before the row's content and 6 elsewhere, turned round right to left.

## Design

The form section builds a `CupertinoListSection` with the form's defaults, so the two share
every measurement and every later fix. Its header and footer go through a theme tweak inside the
list section's own: the form's 13-point grey wins, and the regular weight is set explicitly so
an inset section's bold header style does not reach through.

A form row is a box as wide as it is offered, around a `Padding` with directional insets and a
stretched column. The first line is a row whose control sits in an `Expanded` holding it to the
end, which gives the reference's `Flexible` and end alignment in one.

Writing the rows showed that a list section's card took the width of its rows: tiles fill the
width, so the inset list looked right, but a row that hugs its content left the card 98 points
wide on a 320-point page. The card now always takes the width its margin leaves.

## Left out

- `CupertinoTextFormFieldRow`, the form row built round a text field with validation, which
  needs the form-field state this framework does not have yet in the Apple style.
- The reference's `decoration` (a whole box decoration for the card); the card's colour is
  overridable, its shape is not.

## Tests

- Unit (`cupertinoformsection.rs`): an edge-to-edge form's hairlines from 20 points, its grey
  header and no room under the rows; an inset form's 13-point regular header and footer, its
  card 20 points in and its hairline from 28; a row's label, control at the end, helper and red
  medium error; the row turned round right to left.
- Shell (`cupertino_form_section_tests`): a row's control sits at the end of the line inside the
  card and answers a tap.
