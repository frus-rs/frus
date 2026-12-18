# Milestone 971 — SVG text on a path, turned, stretched, decorated and vertical

Until now, an SVG picture's text drew `<text>` and `<tspan>`, with their positions, anchors and
fonts. Five features were skipped, drawn as plain text along the line, and named by
`Svg::unsupported`:
- text on a path;
- rotated glyphs;
- `textLength`;
- decorations;
- vertical text.

All five are now drawn.

## How

The text was shaped run by run and each run placed whole. Now each run's glyphs are grouped
into **clusters**: the glyphs that draw one character, or the several characters a ligature
joins. Each cluster is placed on its own, in the reference renderer's order:

1. **Flow.** Runs are shaped as before and their clusters laid along the line. A
   `<textPath>` starts a chunk of its own, whose line is the distance along the path.
2. **`textLength`**, inner elements first:
   - `spacing` spreads the clusters;
   - `spacingAndGlyphs` stretches them;
   - in both cases, what follows on the line moves by the difference.
3. **`text-anchor`**, chunk by chunk.
4. **Placing.**
   - *On a path:* each cluster is turned about its middle to follow the path. A cluster
     past the path's end is not drawn.
   - *`rotate`:* each glyph turns about its own start. The last angle given applies to every
     glyph after it.
   - *Vertical text* is laid out horizontally, then turned a quarter clockwise. Each glyph is
     centred on the line; the scripts written upright (Han, kana, Hangul and their
     punctuation) are turned back to stand up.
5. **Decorations.**
   - Underline, overline and line-through are drawn in the paint of the element that asks
     for them: underline and overline beneath the text, line-through above it.
   - On a straight line, one rectangle runs under each stretch of clusters, gaps included.
     On a path or under turned glyphs, there is one rectangle per cluster, turned with it.

The path a `<textPath>` follows is either its own `path` attribute (SVG 2) or the shape its
`href` names (`path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`), with that
shape's `transform`. The parser turns the shape into a path, which is cut into straight pieces
to measure distances along it. A `<textPath>` whose path cannot be found draws nothing, as in a
browser, and is the one text feature `Svg::unsupported` still names.

**`frus_text::LineMetrics`** (new, on `OutlinedLine::metrics`) holds what a decoration and a
vertical line need from the font:
- ascent and descent;
- the underline and strike-through positions;
- the lines' thickness.

The values are read from the font that draws the line's first glyph. A position is taken as
the middle of its line, as FreeType, browsers and the reference renderer read it.

## Checked

**Against the reference renderer** (`text_layout_features_match_the_reference_in_the_same_font`
in `crates/frus-test/tests/svg.rs`):
- One picture per feature, with resvg laying out the same DejaVu Sans files.
- The comparison is made in linear light. Otherwise a line one pixel thin (an underline) is as
  dark as resvg mixes and as light as frus does: the same row, 52 levels apart.
- In the combined picture used first, each feature's ink centroid was within half a pixel of
  resvg's.
- Each feature was broken in turn: no `rotate`, no vertical turn, no centring across the
  vertical line, no `textLength`, no turn along the path, no decorations. Each made its
  picture fail, with 639 to 1768 pixels off against a limit of 512.

**Unit tests** in `frus-svg`:
- a missing path is named and draws nothing;
- the glyphs follow a path, `startOffset` moves them, and nothing is drawn past the path's end;
- `rotate` turns each glyph, and its last angle carries on;
- `textLength` spreads or stretches, and what follows moves;
- decorations are drawn in the decorating element's paint, in order;
- vertical text runs down, centred on its `x`.

**Vertical Japanese.** "日本語abc" in Yu Gothic, laid out vertically, was compared by eye with
resvg using the same font (Windows only, not kept as a test). The kanji stand upright and the
Latin letters lie on their side, as in resvg.

## Not done

- `side`, `method` and `spacing` on `<textPath>` are not read.
- In vertical text, the choice of which characters stand upright follows script ranges rather
  than the full Unicode `Vertical_Orientation` table.
