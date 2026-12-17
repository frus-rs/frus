# Milestone 914 — An Apple-style text field

Part of the Cupertino family in the stability audit (T-54). An app styled for iOS had Apple
buttons and switches but only the Material text field, with its floating label, its outline
or underline and its 56-pixel height.

## Objective

`CupertinoTextField`, matching the reference's:

- a box with a white fill (black in the dark), 5-pixel corners and a hairline border of 20 %
  black (20 % white in the dark); a disabled field's box is `#FAFAFA` (`#050505`) unless its
  fill was set;
- the text padded by 7 on every side, in the Apple-style theme's text style (17 pixels, the
  label colour), the placeholder in the placeholder grey, a 2-pixel caret rounded by 2 in the
  theme's primary colour;
- a prefix and a suffix inside the box, outside the padding, and a clear button: each shown
  according to an `OverlayVisibilityMode` (`Never`, `Editing` while there is text,
  `NotEditing` while there is none, `Always`). The prefix and the suffix are shown always by
  default and the clear button never. A suffix that shows takes the clear button's place;
- the clear button sends the field's `on_input` with the empty text, and is announced as a
  button labelled with the localized "Clear" (or `clear_button_semantic_label`);
- `CupertinoTextField::borderless`, the reference's constructor with no box;
- the box's fill, border, corners, the padding, the text and placeholder styles, the caret
  colour and the width can be set.

## Design

Like `SearchBar`, the widget is a container around a borderless `TextField`. It is built
against its theme (`build_themed`) into a row: the prefix, the field in an `Expanded`, then
the suffix or the clear button. The widget paints the box.

The inner `TextField` is made in `new` and kept until the build. Its builders that are not
about looks are reached with `field(|f| ...)`: obscured text, keyboard type, input action,
several lines, length limits, autofill and the rest. Repeating the forty or so `TextField`
builders here would be a second list to keep in step with the first. `on_input`, `on_submit`
and `enabled` are on the widget itself, because it needs them too (the clear button, the
disabled fill).

The field needed one new thing: a vertical padding of the caller's choosing.
`TextFieldStyle::padding_y` replaces the variant's own padding above and below the text, as
`padding_x` already did either side. With it the inner field is exactly the reference's
padded editable text, 7 all round, and a tap anywhere in the box but the prefix and suffix
lands on the field.

The clear button is painted, not taken from an icon font: the icon fonts are optional cargo
features (a missing glyph is a box), and the button must always be there. It is a circle with
a thick cross cut out of it (an even-odd path), so the box shows through the cross as it does
on the platform.

## Alternatives weighed

- **A variant of `TextField`.** A fourth `TextFieldVariant` would have put the Apple box,
  prefix and suffix modes and clear button inside the 7,000-line field, which already carries
  the Material decoration. Composition keeps the field one thing, as `SearchBar` does.
- **Copying every `TextField` builder.** More discoverable, but a second list of builders to
  keep in step; `field` reaches all of them, current and future.

## Left out

- The reference's search field, `CupertinoSearchTextField`, is the next milestone.
- The reference positions the caret 2 device pixels left of where the text puts it. This
  field draws it where the text puts it.
- Selection colour: the reference uses the primary colour at 20 %; this field keeps the
  theme's text selection colour.

## Tests

`frus-widgets`, `cupertinotextfield::tests`: the visibility modes; the box (fill, hairline,
corners, height of a 17-pixel line plus 14, light and dark); the disabled fill and a set one;
a changed box and the borderless one; the placeholder while empty; the clear button shown by
mode, sending the empty text, announced, and doing nothing while the field is empty; a suffix
taking the clear button's place, and giving it back when hidden; the inner field obscuring
its text through `field`; the glyph's even-odd cut.

`frus-shell`, `cupertino_text_field_tests`: through the driver, a value set by an assistive
technology reaches the application, the clear button appears with the text, and pressing it
empties the field.

## On a phone

Checked on an Android 10 phone with a field of placeholder "Name" and a clear button shown
with text. A tap opens the keyboard, typed text reaches the application and the clear button
appears with it. Two things were wrong, and are fixed as milestone 959:

- **The clear button took the focus away.** It is a button beside the inner field, so a tap
  on it was a tap outside the field and the field lost the focus. The reference wraps the
  whole box in a tap region. frus now has one: `Widget::tap_region`, recorded by the walk
  around every focus stop inside it, and the shell treats a press in the focused stop's region,
  off any other field, as no press outside it (neither `tap_outside` nor `on_tap_outside`).
- **The keyboard typed the cleared text back.** With the focus kept, the next letter brought
  the old word back ("Hello", cleared, then "abc" read "Helloabc"): the keyboard keeps its own
  copy of the field and was never told of the change. The shell now remembers the text it last
  told the keyboard; a focused field whose text moves away from it was changed by the
  application, and the keyboard is started again on the new text, as an Android editor's
  `setText` does and as the reference does.

After both: "Hello", cleared (caret left in the empty field), then typing reads "Abc", the
keyboard capitalising the start of an empty field again; two deletes and two letters read
"Apq".

`frus-shell`, `cupertino_text_field_tests::a_tap_on_the_clear_button_keeps_the_field_focused`
holds the first through the driver. The second is Android's keyboard and is checked there.
