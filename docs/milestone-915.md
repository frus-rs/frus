# Milestone 915 — An Apple-style search field

Part of the Cupertino family in the stability audit (T-54), after the text field of milestone
914. A search box styled for iOS is the grey pill with a magnifier, not a white text box.

## Objective

`CupertinoSearchTextField`, matching the reference's:

- a `CupertinoTextField` in a pill filled with the tertiary system fill (12 % grey, 24 % in
  the dark), with 9-pixel corners and no border; a disabled field keeps its fill;
- the query padded by 5.5 either side and 8 above and below;
- a magnifier before the query, 6 from the start and 8 from the top and bottom, and a filled
  clear circle after it, 5 from the end, both 20 pixels in the secondary label colour, both
  growing with the reader's text size;
- the circle shown while there is a query (`suffix_mode`, `Editing` by default); a tap sends
  the empty query through `on_input`, or the message given to `on_suffix_tap`; clearing an
  empty query sends nothing;
- the localized "Search" as the placeholder, in the secondary label colour, and *Search* on the
  keyboard's action key;
- each icon (`prefix_icon`, `suffix_icon`), its insets, the icons' colour and size, the fill,
  the corners, the padding and the placeholder and text styles can be changed, and
  `field(|f| ...)` reaches the inner `TextField`.

## Design

The widget configures a `CupertinoTextField` and hands every layout and paint question to it:
its style, its fill axes, its children, its paint. There is no node of its own, so the field
lays out exactly as a `CupertinoTextField` would, and nothing has to forward the field's
layout traits through a wrapper. The theme-dependent parts (the fill, the icon and placeholder
colours) are resolved when the widget is built against its theme.

The magnifier and the circle are painted, as the text field's clear button is: the icon fonts
are optional cargo features, and a search field must always show its magnifier. The magnifier
is a ring (an even-odd path, so its middle shows the pill) and a handle turned 45 degrees.
The circle is the text field's clear glyph, drawn at the icons' size.

`CupertinoTextField` needed two new things: a horizontal padding different from the vertical
(`padding_symmetric`), since the search field's is 5.5 by 8, and a default fill resolved
against the theme when painted, so the grey follows a switch to the dark theme without the
search field resolving it itself.

Writing the placeholder's test found a bug: `TextField` painted its placeholder in the
theme's muted colour whatever the style said, though `TextFieldStyle::label_color` claimed
to colour the hint. So `CupertinoTextField`'s placeholder colour (milestone 914) never took,
and neither did the Material search bar's hint colour. `TextFieldStyle` now has a
`hint_color`, unset by default so other fields keep their muted hint, and both use it.

## Alternatives weighed

- **A wrapper node around the text field.** Simpler to write, but a transparent wrapper must
  forward every layout trait of its child (fill axes, soft extent, width) or the layout breaks;
  delegating avoids the node altogether.
- **A `search` flag on `CupertinoTextField`.** The reference keeps them separate widgets with
  different defaults; a flag would make every default depend on it.

## Left out

- The reference fades the icons and the placeholder, and lifts them, when the field is
  squeezed shorter than its icons, as a navigation bar's search field is when it collapses on
  scroll. frus has no collapsing navigation bar search field yet; the fade comes with it.
- The reference hides the magnifier while the field has focus once the text scale makes it 30
  pixels or more. The magnifier here always shows.

## Tests

`frus-widgets`, `cupertinosearchfield::tests`: the pill (fill light and dark, corners, no
border, height); the "Search" placeholder in the secondary label colour, a set placeholder,
and the magnifier; the circle shown with a query, clearing it, announced, and sending nothing
for an empty query; `on_suffix_tap` replacing the clear, a disabled field ignoring the circle
and keeping its fill; a changed fill, corners, width, icon and icon colour; the *Search*
action key; the magnifier within its box.

`frus-shell`, `cupertino_search_field_tests`: through the driver, typing a query shows the
circle, and pressing it empties the field.

## On a phone

The search field wraps a text field and hands the walk its children, so the walk sees the
search field and not the text field's tap region (milestone 959): a tap on the magnifier or
the clear circle took the focus away. It now answers `tap_region` from the field it is built
on, and `cupertino_search_field_tests::the_magnifier_and_the_clear_circle_keep_the_field_focused`
holds it (it fails without the forward).

Checked on an Android 10 phone afterwards: "rust" typed reads "Rust" (the keyboard capitalises);
a tap on the magnifier leaves the field focused, and "y" makes it "Rusty"; the clear circle
empties it with the caret left in, and "go" then reads "Go" with no stale text; a tap on the
page above the keyboard takes the focus away and closes the keyboard.
